//! What is playing, from whichever app plays it.
use crate::image::{self, Pixels};
use crate::util::process_path;
use crate::Post;
use smooth_core::i18n::one_line;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::Instant;
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Storage::Streams::*;

type Session = GlobalSystemMediaTransportControlsSession;
type Manager = GlobalSystemMediaTransportControlsSessionManager;

#[derive(Clone, Debug)]
pub struct Track {
    pub app: String,
    pub title: String,
    pub artist: String,
    /// What a song is from. Videos have none, nor do pages that do not say what they play.
    pub album: String,
    pub cover: Option<Arc<Pixels>>,
    pub playing: bool,
    /// Seconds at the moment `at`.
    pub position: f64,
    pub duration: f64,
    pub at: Instant,
    pub can_seek: bool,
}
impl Track {
    pub fn now(&self) -> f64 {
        let p = self.position + if self.playing { self.at.elapsed().as_secs_f64() } else { 0.0 };
        if self.duration > 0.0 {
            p.min(self.duration)
        } else {
            p
        }
    }
}
impl PartialEq for Track {
    fn eq(&self, o: &Self) -> bool {
        let same_cover = match (&self.cover, &o.cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same_cover
            && (&self.app, &self.title, &self.artist, &self.album, self.playing, self.duration, self.can_seek) == (&o.app, &o.title, &o.artist, &o.album, o.playing, o.duration, o.can_seek)
            && (self.now() - o.now()).abs() < 1.5
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    /// Sessions came or went; look again.
    Sessions,
    /// Something about the current one changed.
    Changed,
    /// Title or cover changed.
    Song,
    Toggle,
    Players,
    /// Title or cover of one of the players changed.
    Renamed(u64),
    Preview(u64, Button),
    /// The first is only a helper of the second, which is on show in its place.
    Joined(u64, u64),
    /// Go to a second in what that player plays.
    Jump(u64, f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Previous,
    Play,
    Pause,
    Next,
}

/// One of the apps with something to play, current or not.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub key: u64,
    pub app: String,
    /// The program that started this one, if both are parts of one app.
    pub of: Option<String>,
    pub playing: bool,
    pub can_play_pause: bool,
    pub can_prev: bool,
    pub can_next: bool,
    /// What it plays. The title may be empty.
    pub track: Option<Track>,
}
impl Player {
    pub fn cover(&self) -> Option<&Arc<Pixels>> {
        self.track.as_ref()?.cover.as_ref()
    }
}

/// Title, artist, cover and album.
type Song = (String, String, Option<Arc<Pixels>>, String);

/// What a session plays now. The same picture object stays when nothing changed, so nothing is redrawn.
fn song(s: &Session, was: &Song) -> Song {
    let Ok(p) = s.TryGetMediaPropertiesAsync().and_then(|a| a.join()) else { return was.clone() };
    let title = p.Title().map(|t| one_line(&t.to_string())).unwrap_or_default();
    let artist = p.Artist().map(|t| one_line(&t.to_string())).unwrap_or_default();
    let album = p.AlbumTitle().map(|t| one_line(&t.to_string())).unwrap_or_default();
    let new = p.Thumbnail().ok().and_then(|t| cover(&t));
    if was.0 == title && was.1 == artist && was.3 == album && was.2.as_deref() == new.as_ref() {
        was.clone()
    } else {
        (title, artist, new.map(Arc::new), album)
    }
}

/// Of each app the one player that counts. Some begin a new one with every film and leave the old ones behind, which play on
/// for ever as far as Windows knows. So it is the one heard from last, unless it has no name and another has. With each:
/// when it last said where it is.
fn living(all: Vec<(Player, i64)>) -> Vec<Player> {
    let rank = |(p, heard): &(Player, i64)| (named(p), *heard, p.playing, p.key);
    let best = |a: &(Player, i64)| all.iter().filter(|b| b.0.app.eq_ignore_ascii_case(&a.0.app)).all(|b| rank(b) <= rank(a));
    let keep: Vec<bool> = all.iter().map(best).collect();
    all.into_iter().zip(keep).filter(|p| p.1).map(|p| p.0 .0).collect()
}
fn named(p: &Player) -> bool {
    p.track.as_ref().is_some_and(|t| !t.title.is_empty())
}
/// The player to show when Windows points at the one with the key `now`, which may have no name. `kept`: the one shown
/// until now.
fn to_show(all: &[&Player], now: u64, kept: Option<u64>) -> u64 {
    if all.iter().find(|p| p.key == now).is_none_or(|p| named(p)) {
        return now;
    }
    // The first of the best ones.
    let others = all.iter().rev().filter(|q| named(q) && (q.playing || Some(q.key) == kept));
    others.max_by_key(|q| (q.playing, Some(q.key) == kept)).map_or(now, |q| q.key)
}

/// The program that started all those with this file name, from the folder they are in themselves: they are its helpers.
/// One that makes small pictures of a video, for example, calls itself a player like the app it does that for.
fn helper_of(file: &str) -> Option<String> {
    if !file.to_lowercase().ends_with(".exe") {
        return None;
    }
    let all = crate::util::running(file).into_iter().map(|(pid, parent)| Some((process_path(pid)?, process_path(parent))));
    starter(&all.collect::<Option<Vec<_>>>()?)
}
/// The one program that started all of these. With each its file, and that of what started it if that still runs.
fn starter(all: &[(String, Option<String>)]) -> Option<String> {
    let place = |p: &str| p.rsplit_once('\\').map(|p| p.0.to_lowercase());
    let (own, by) = all.iter().find_map(|(own, by)| Some((own, by.as_ref()?)))?;
    let helps = !own.eq_ignore_ascii_case(by) && place(own) == place(by);
    // One left behind by a program that has ended is of the same kind if it is the same file.
    let same = all.iter().all(|(o, b)| o.eq_ignore_ascii_case(own) && b.as_ref().is_none_or(|b| b.eq_ignore_ascii_case(by)));
    (helps && same).then(|| by.clone())
}
struct Transport {
    key: u64,
    app: String,
    of: Option<String>,
    session: Session,
    song: Song,
    tokens: [i64; 3],
}
impl Transport {
    /// `old`: the ones before, for the pictures they have already.
    fn new(key: u64, session: Session, old: &[Transport], tx: &Sender<Cmd>) -> Result<Self> {
        let app = session.SourceAppUserModelId()?.to_string();
        let send = |c: Cmd| {
            let tx = tx.clone();
            move || {
                let _ = tx.send(c);
                Ok(())
            }
        };
        let (a, b, c) = (send(Cmd::Renamed(key)), send(Cmd::Players), send(Cmd::Players));
        let tokens = [
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| a()))?,
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| b()))?,
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| c()))?,
        ];
        let was = old.iter().find(|o| o.app == app).map_or_else(Song::default, |o| o.song.clone());
        let song = song(&session, &was);
        Ok(Self { key, of: helper_of(&app), app, session, song, tokens })
    }

    fn state(&self) -> Result<Player> {
        let info = self.session.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        Ok(Player {
            key: self.key,
            app: self.app.clone(),
            of: self.of.clone(),
            playing,
            can_play_pause: c.IsPlayPauseToggleEnabled()? || if playing { c.IsPauseEnabled()? } else { c.IsPlayEnabled()? },
            can_prev: c.IsPreviousEnabled()?,
            can_next: c.IsNextEnabled()?,
            track: read(&self.session, &self.song).ok(),
        })
    }

    /// When it last said where it is.
    fn heard(&self) -> i64 {
        self.session.GetTimelineProperties().and_then(|t| t.LastUpdatedTime()).map_or(0, |t| t.UniversalTime)
    }

    fn press(&self, button: Button) -> Result<()> {
        let s = &self.session;
        let info = s.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        match button {
            Button::Previous if c.IsPreviousEnabled()? => {
                s.TrySkipPreviousAsync()?;
            }
            Button::Next if c.IsNextEnabled()? => {
                s.TrySkipNextAsync()?;
            }
            Button::Pause if playing && c.IsPauseEnabled()? => {
                s.TryPauseAsync()?;
            }
            Button::Play if !playing && c.IsPlayEnabled()? => {
                s.TryPlayAsync()?;
            }
            Button::Play | Button::Pause if playing == (button == Button::Pause) && c.IsPlayPauseToggleEnabled()? => {
                s.TryTogglePlayPauseAsync()?;
            }
            _ => {}
        }
        Ok(())
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

const TICKS: f64 = 1e7;
/// Pixels of a cover. The largest one shown is 92 units wide.
const COVER: u32 = 256;

fn cover(r: &IRandomAccessStreamReference) -> Option<Pixels> {
    let s = r.OpenReadAsync().ok()?.join().ok()?;
    image::decode(&whole(&s.GetInputStreamAt(0).ok()?)?, COVER).ok()
}
/// All there is to read, unless that is too much for a picture. Some players do not know beforehand how much it is, or hand
/// it over in pieces.
fn whole(s: &IInputStream) -> Option<Vec<u8>> {
    let from = DataReader::CreateDataReader(s).ok()?;
    let mut all = vec![];
    loop {
        let (had, more) = (all.len(), from.LoadAsync(1 << 16).ok()?.join().ok()? as usize);
        if more == 0 {
            return Some(all);
        }
        if had + more > 20_000_000 {
            return None;
        }
        all.resize(had + more, 0);
        from.ReadBytes(&mut all[had..]).ok()?;
    }
}

struct Watch {
    session: Session,
    tokens: [i64; 3],
}
impl Watch {
    fn new(session: Session, tx: &Sender<Cmd>) -> Result<Watch> {
        let send = |c: Cmd| {
            let tx = tx.clone();
            move || {
                let _ = tx.send(c);
                Ok(())
            }
        };
        let (a, b, c) = (send(Cmd::Song), send(Cmd::Changed), send(Cmd::Changed));
        let tokens = [
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| a()))?,
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| b()))?,
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| c()))?,
        ];
        Ok(Watch { session, tokens })
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

fn read(s: &Session, song: &Song) -> Result<Track> {
    let i = s.GetPlaybackInfo()?;
    let c = i.Controls()?;
    let t = s.GetTimelineProperties()?;
    let playing = i.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let end = t.EndTime()?.Duration as f64 / TICKS - t.StartTime()?.Duration as f64 / TICKS;
    // The position is as old as its timestamp says.
    let stamp = t.LastUpdatedTime()?.UniversalTime as f64 / TICKS - 11_644_473_600.0;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let age = if playing && stamp > 1e9 { (now - stamp).clamp(0.0, 6.0 * 3600.0) } else { 0.0 };
    Ok(Track {
        app: s.SourceAppUserModelId()?.to_string(),
        title: song.0.clone(),
        artist: song.1.clone(),
        cover: song.2.clone(),
        album: song.3.clone(),
        playing,
        position: (t.Position()?.Duration as f64 / TICKS + age).max(0.0),
        duration: end.max(0.0),
        at: Instant::now(),
        can_seek: c.IsPlaybackPositionEnabled()? && end > 0.0,
    })
}

pub fn start(post: Post<Option<Track>>, post_players: Post<Vec<Player>>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("media", move || {
        let Ok(m) = Manager::RequestAsync().and_then(|a| a.join()) else { return };
        let send = own.clone();
        let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let send = own.clone();
        let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let mut watch: Option<Watch> = None;
        let mut current = Song::default();
        // Nothing playing is told too at first, so that whoever listens knows that what comes later has just begun.
        let mut last: Option<Option<Track>> = None;
        let mut cmd = Cmd::Sessions;
        let mut transports: Vec<Transport> = vec![];
        let mut players: Vec<Player> = vec![];
        let mut sequence = 0;
        let mut joined = std::collections::HashMap::new();
        loop {
            if cmd == Cmd::Sessions {
                let all: Vec<Session> = m.GetSessions().map(|v| v.into_iter().collect()).unwrap_or_default();
                // Only the very same session keeps its number: a stale click must never control a replacement.
                let mut old = std::mem::take(&mut transports);
                for s in all {
                    let next = match old.iter().position(|t| t.session == s) {
                        Some(i) => Some(old.swap_remove(i)),
                        None => {
                            sequence += 1;
                            Transport::new(sequence, s, &old, &own).ok()
                        }
                    };
                    transports.extend(next);
                }
            }
            match cmd {
                Cmd::Preview(key, button) => {
                    if let Some(p) = transports.iter().find(|p| p.key == key) {
                        let _ = p.press(button);
                    }
                }
                Cmd::Jump(key, t) => {
                    if let Some(p) = transports.iter().find(|p| p.key == key) {
                        let _ = p.session.TryChangePlaybackPositionAsync((t * TICKS) as i64);
                    }
                }
                Cmd::Joined(a, b) => {
                    joined.insert(a, b);
                }
                Cmd::Renamed(key) => {
                    if let Some(p) = transports.iter_mut().find(|p| p.key == key) {
                        p.song = song(&p.session, &p.song);
                    }
                }
                _ => {}
            }
            if matches!(cmd, Cmd::Sessions | Cmd::Players | Cmd::Renamed(_)) {
                let next = living(transports.iter().filter_map(|p| Some((p.state().ok()?, p.heard()))).collect());
                if players != next {
                    players = next;
                    post_players(players.clone());
                }
            }
            if matches!(cmd, Cmd::Sessions | Cmd::Joined(..) | Cmd::Players | Cmd::Renamed(_)) || watch.is_none() {
                let key = |s: &Session| transports.iter().find(|t| t.session == *s).map(|t| t.key);
                let chosen = m.GetCurrentSession().ok().map(|c| {
                    // Windows may hand out another object for the same session, or point at one that was left behind: the
                    // name of the app says enough. All with the name of a helper are helpers.
                    let app = c.SourceAppUserModelId().map(|a| a.to_string()).unwrap_or_default();
                    let whole = transports.iter().filter(|t| t.app == app).find_map(|t| joined.get(&t.key)).copied();
                    let its = || players.iter().find(|p| p.app.eq_ignore_ascii_case(&app)).map(|p| p.key);
                    let own: Vec<&Player> = players.iter().filter(|p| !joined.contains_key(&p.key)).collect();
                    let best = whole.or_else(its).map(|k| to_show(&own, k, watch.as_ref().and_then(|w| key(&w.session))));
                    best.and_then(|k| transports.iter().find(|t| t.key == k)).map_or(c, |t| t.session.clone())
                });
                let same = matches!((&watch, &chosen), (Some(w), Some(c)) if w.session == *c);
                if !same {
                    watch = chosen.and_then(|c| Watch::new(c, &own).ok());
                    cmd = Cmd::Song;
                }
            }
            if let Some(w) = &watch {
                if cmd == Cmd::Toggle {
                    let _ = w.session.TryTogglePlayPauseAsync();
                }
                if cmd == Cmd::Song {
                    // Of the player with the same session, so that both share one picture.
                    match transports.iter_mut().find(|t| t.session == w.session) {
                        Some(t) => {
                            t.song = song(&w.session, &t.song);
                            current = t.song.clone();
                        }
                        None => current = song(&w.session, &current),
                    }
                }
            } else {
                current = Song::default();
            }
            let now = watch.as_ref().and_then(|w| read(&w.session, &current).ok()).filter(|t| !t.title.is_empty());
            if last.as_ref() != Some(&now) {
                last = Some(now.clone());
                post(now);
            }
            cmd = match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            };
            // Players announce every change several times over.
            while cmd == Cmd::Changed {
                match rx.try_recv() {
                    Ok(c) => cmd = c,
                    Err(_) => break,
                }
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(key: u64, app: &str, title: &str, playing: bool) -> Player {
        let track =
            Track { app: app.into(), title: title.into(), artist: String::new(), album: String::new(), cover: None, playing, position: 0.0, duration: 0.0, at: Instant::now(), can_seek: false };
        Player { key, app: app.into(), of: None, playing, can_play_pause: true, can_prev: false, can_next: false, track: Some(track) }
    }

    #[test]
    fn a_cover_is_read_to_its_end() {
        let all: Vec<u8> = (0..150_000u32).map(|i| (i % 251) as u8).collect();
        let s = InMemoryRandomAccessStream::new().unwrap();
        let to = DataWriter::CreateDataWriter(&s).unwrap();
        to.WriteBytes(&all).unwrap();
        to.StoreAsync().unwrap().join().unwrap();
        assert!(whole(&s.GetInputStreamAt(0).unwrap()).unwrap() == all);
        assert_eq!(whole(&InMemoryRandomAccessStream::new().unwrap().GetInputStreamAt(0).unwrap()), Some(vec![]));
    }

    #[test]
    fn an_app_has_one_player() {
        let keys = |all: &[(Player, i64)]| living(all.to_vec()).iter().map(|p| p.key).collect::<Vec<_>>();
        // The film is paused by now, but was left behind twice while it played, and once in the middle of another.
        let mut all = vec![(player(1, "films", "New", true), 10), (player(2, "songs", "Song", false), 5), (player(3, "Films", "New", true), 20), (player(4, "films", "New", false), 30)];
        all.push((player(5, "films", "Old", true), 1));
        assert_eq!(keys(&all), [2, 4]);
        // What has just begun has no name yet.
        all.push((player(6, "films", "", true), 40));
        assert_eq!(keys(&all), [2, 4]);
        // Some never say where they are.
        assert_eq!(keys(&[(player(1, "x", "A", true), 0), (player(2, "x", "B", false), 0)]), [1]);
        assert_eq!(keys(&[(player(1, "x", "A", false), 0), (player(2, "x", "B", false), 0)]), [2]);
    }

    #[test]
    fn a_player_without_a_name_gives_way() {
        let mut all = [player(1, "films", "", true), player(2, "songs", "Song", false), player(3, "talk", "Talk", true)];
        let show = |all: &[Player], now, kept| to_show(&all.iter().collect::<Vec<_>>(), now, kept);
        assert_eq!([1, 2, 3, 9].map(|now| show(&all, now, None)), [3, 2, 3, 9]);
        // Something new has no name yet: what was there stays until it has.
        assert_eq!(show(&all[..2], 1, Some(2)), 2);
        all[2].playing = false;
        assert_eq!((show(&all, 1, Some(3)), show(&all, 1, None)), (3, 1));
    }
    #[test]
    fn helpers_are_those_of_one_program() {
        let of = |all: &[(&str, &str)]| starter(&all.iter().map(|(a, b)| (a.to_string(), (!b.is_empty()).then(|| b.to_string()))).collect::<Vec<_>>());
        let (tool, app) = (r"C:\Films\tool.exe", r"C:\Films\films.exe");
        assert_eq!(of(&[(tool, app), (tool, app)]).as_deref(), Some(app));
        assert_eq!(of(&[(tool, ""), (tool, app)]).as_deref(), Some(app), "one was left behind");
        assert_eq!(of(&[(r"C:\Tool\tool.exe", ""), (tool, app)]), None, "another copy");
        assert_eq!(of(&[(tool, r"C:\Windows\explorer.exe"), (tool, app)]), None);
        assert_eq!((of(&[(tool, tool)]), of(&[(tool, "")]), of(&[])), (None, None, None));
    }
}
