//! Notifications of the phone, over Bluetooth. The app there (smooth-phone) waits until this PC calls: it is the phone that
//! has to save its battery.
use crate::image::{decode, Pixels};
use crate::notify::{Event, Note};
use crate::util::{now, text};
use crate::Post;
use smooth_core::i18n::tr;
use smooth_core::phone::{self, read, List, Said, CALL};
use smooth_core::toast::{Face, Lasts, Offer};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::windows::io::FromRawSocket;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use windows::core::GUID;
use windows::Win32::Devices::Bluetooth::*;
use windows::Win32::Networking::WinSock::*;

/// What the app on the phone goes by.
const SERVICE: GUID = GUID::from_u128(0x7b1d6c2e_5a0f_4c53_9a63_0d6f2f5c8e41);
/// The names of its apps and pictures begin with this here.
pub const FROM: &str = "phone:";
/// How often to call a phone that does not answer. It disturbs other devices for a moment, headphones above all.
const AGAIN: Duration = Duration::from_secs(120);
/// One that hangs up sooner than this does not want this PC, or not yet.
const BRIEF: Duration = Duration::from_secs(5);
/// The longest line there is room for. A picture takes some 50 KB.
const LONGEST: u64 = 1 << 20;

pub enum Heard {
    Notes(Event),
    /// The phone with this name is there, how full its battery is and whether it is being charged; `None` when it is gone.
    Battery(String, Option<(u8, bool)>),
    /// It no longer makes itself heard.
    Found,
}
#[derive(Clone, Debug)]
pub enum Cmd {
    On(bool),
    /// It may be near again.
    Look,
    Remove(Vec<u32>),
    Reply(u32, String),
    /// Reject the call, or only let it ring without a sound.
    Call(bool),
    /// Make itself heard so that one can find it, or no longer.
    Ring(bool),
    Clear,
    /// What it has said, and that it is gone. Both with the number of the call.
    Line(u32, String),
    Lost(u32),
}

/// The pictures it has sent, as the files they are.
static PICTURES: LazyLock<Mutex<HashMap<String, Vec<u8>>>> = LazyLock::new(Default::default);
pub fn picture(name: &str) -> Option<Pixels> {
    let all = PICTURES.lock().unwrap();
    decode(all.get(name)?, 96).ok()
}

/// Nothing happens until it is told to begin.
pub fn start(post: Post<Heard>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("phone", move || {
        unsafe { WSAStartup(0x0202, &mut WSADATA::default()) };
        let (mut on, mut calls) = (false, 0);
        let mut peer: Option<Arc<TcpStream>> = None;
        let mut name = String::new();
        let mut since = Instant::now();
        let mut list = List::default();
        // Who calls, and since when.
        let mut caller: Option<(phone::Call, i64)> = None;
        loop {
            let cmd = match rx.recv_timeout(if on && peer.is_none() { AGAIN } else { Duration::MAX }) {
                Err(RecvTimeoutError::Disconnected) => break,
                c => c.unwrap_or(Cmd::Look),
            };
            let calls_now = match cmd {
                Cmd::On(_) | Cmd::Look => true,
                Cmd::Lost(_) => since.elapsed() > BRIEF,
                _ => false,
            };
            let before = caller.clone();
            let mut news = None;
            let mut say = vec![];
            match cmd {
                Cmd::On(true) => on = true,
                Cmd::On(false) => {
                    (on, caller) = (false, None);
                    list.forget();
                    PICTURES.lock().unwrap().clear();
                    hang_up(&mut peer);
                    post(Heard::Battery(name.clone(), None));
                }
                Cmd::Look => {}
                Cmd::Remove(ids) => {
                    caller.take_if(|_| ids.contains(&CALL));
                    say = list.dismiss(&ids);
                }
                Cmd::Call(reject) => say.push(phone::call(reject)),
                Cmd::Ring(on) => say.push(phone::ring(on)),
                Cmd::Reply(id, text) => {
                    let sent = list.reply(id, &text).is_some_and(|line| peer.as_deref().is_some_and(|p| tell(p, &line)));
                    if sent {
                        list.dismiss(&[id]);
                    } else if let Some(n) = list.notes.iter().find(|n| n.0 == id) {
                        post(Heard::Notes(Event::Unsent(n.1.title.clone())));
                    }
                }
                Cmd::Clear => {
                    caller = None;
                    say = list.dismiss(&list.notes.iter().map(|n| n.0).collect::<Vec<_>>());
                }
                Cmd::Line(n, line) if n == calls && peer.is_some() => match read(&line) {
                    Some(Said::Picture(name, png)) => drop(PICTURES.lock().unwrap().insert(format!("{FROM}{name}"), png)),
                    Some(Said::Battery(b, charging)) => post(Heard::Battery(name.clone(), Some((b, charging)))),
                    Some(Said::Found) => post(Heard::Found),
                    Some(Said::Call(c)) => {
                        news = (c.is_some() && caller.is_none()).then_some(CALL);
                        let since = caller.as_ref().map_or_else(now, |c| c.1);
                        caller = c.map(|c| (c, since));
                    }
                    Some(said) => {
                        let failed = if let Said::Failed(key) = &said { Some(key.clone()) } else { None };
                        let (id, answer) = list.hear(said);
                        if let Some(title) = failed.and_then(|k| list.title(&k).map(str::to_string)) {
                            post(Heard::Notes(Event::Unsent(title)));
                        }
                        (news, say) = (id, answer.into_iter().collect());
                    }
                    None => {}
                },
                Cmd::Lost(n) if n == calls && peer.is_some() => {
                    hang_up(&mut peer);
                    caller = None;
                    // What is on it is not to be read here while it is somewhere else.
                    list.lost();
                    PICTURES.lock().unwrap().clear();
                    post(Heard::Battery(name.clone(), None));
                }
                Cmd::Line(..) | Cmd::Lost(_) => {}
            }
            for line in say {
                // If it does not get there, the phone hears of it the next time.
                let _ = peer.as_deref().map(|p| tell(p, &line));
            }
            if list.changed() || caller != before || news.is_some() {
                let mut all: Vec<Note> = list.notes.iter().map(|(id, n)| note(*id, n)).chain(caller.iter().map(|(c, since)| calls_you(c, *since))).collect();
                all.sort_by_key(|n| std::cmp::Reverse(n.at));
                post(Heard::Notes(Event::All(all, news.into_iter().collect())));
            }
            if calls_now && on && peer.is_none() {
                if let Some((s, who)) = phones().into_iter().find_map(|(address, name)| Some((Arc::new(call(address)?), name))) {
                    calls += 1;
                    since = Instant::now();
                    name = who;
                    PICTURES.lock().unwrap().clear();
                    list.opened();
                    peer = Some(s.clone());
                    listen(s, calls, own.clone());
                }
            }
        }
    });
    tx
}
fn tell(mut phone: &TcpStream, line: &str) -> bool {
    phone.write_all(format!("{line}\n").as_bytes()).is_ok()
}
fn note(id: u32, n: &smooth_core::phone::Note) -> Note {
    let offer = n.reply.as_ref().map_or(Offer::default(), |r| Offer { field: Some(r.clone()), send: Some(tr("Send").into()), buttons: vec![] });
    Note {
        id,
        app: n.app.clone(),
        aumid: format!("{FROM}{}", n.app),
        title: if n.title.is_empty() { n.app.clone() } else { n.title.clone() },
        body: n.text.clone(),
        said: n.said.clone(),
        at: n.at,
        face: n.face.as_ref().map(|(name, round)| Face { path: format!("{FROM}{name}"), round: *round }),
        lasts: Default::default(),
        later: offer.clone(),
        offer,
    }
}
fn calls_you(c: &phone::Call, since: i64) -> Note {
    let title = [&c.who, &c.number].into_iter().find(|t| !t.is_empty()).map_or(tr("Unknown number"), |t| t);
    let offer = Offer { buttons: vec![tr("Silence").into(), tr("Reject").into()], ..Default::default() };
    Note {
        id: CALL,
        app: c.app.clone(),
        aumid: format!("{FROM}{}", c.app),
        title: title.into(),
        body: if c.who.is_empty() || c.number.is_empty() { tr("Incoming call").into() } else { format!("{} · {}", tr("Incoming call"), c.number) },
        at: since,
        face: None,
        lasts: Lasts::Stays,
        later: offer.clone(),
        said: vec![],
        offer,
    }
}
fn listen(phone: Arc<TcpStream>, call: u32, to: Sender<Cmd>) {
    crate::util::thread("phone lines", move || {
        let mut from = BufReader::new(&*phone);
        while let Some(line) = next(&mut from) {
            let _ = to.send(Cmd::Line(call, line));
        }
        let _ = to.send(Cmd::Lost(call));
    });
}
/// The next line, or `None` if it is over or makes no sense.
fn next(from: &mut impl BufRead) -> Option<String> {
    let mut line = vec![];
    from.take(LONGEST).read_until(b'\n', &mut line).ok()?;
    (line.pop() == Some(b'\n')).then(|| String::from_utf8(line).ok())?
}
fn hang_up(phone: &mut Option<Arc<TcpStream>>) {
    if let Some(p) = phone.take() {
        // The other thread still waits for it to say something.
        let _ = p.shutdown(Shutdown::Both);
    }
}

/// The addresses and names of the phones this PC is paired with.
fn phones() -> Vec<(u64, String)> {
    let ask = BLUETOOTH_DEVICE_SEARCH_PARAMS { dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32, fReturnAuthenticated: true.into(), ..Default::default() };
    let mut d = BLUETOOTH_DEVICE_INFO { dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() };
    let mut out = vec![];
    unsafe {
        let Ok(find) = BluetoothFindFirstDevice(&ask, &mut d) else { return out };
        loop {
            // What it is in general: a computer, a phone, something to listen with.
            if d.ulClassofDevice >> 8 & 0x1f == 2 {
                out.push((d.Address.Anonymous.ullLong, text(&d.szName)));
            }
            if BluetoothFindNextDevice(find, &mut d).is_err() {
                break;
            }
        }
        let _ = BluetoothFindDeviceClose(find);
    }
    out
}
/// Only over a connection that is encrypted, with the key from when the two were paired: anybody can say that they have the
/// address of the phone. Takes some seconds if it is not near.
fn call(address: u64) -> Option<TcpStream> {
    let to = SOCKADDR_BTH { addressFamily: AF_BTH, btAddr: address, serviceClassId: SERVICE, port: 0 };
    unsafe {
        let s = socket(AF_BTH as i32, SOCK_STREAM, BTHPROTO_RFCOMM as i32).ok()?;
        // This one only reads, writes and closes, which is the same for all of them.
        let s = (s, TcpStream::from_raw_socket(s.0 as _));
        for what in [SO_BTH_AUTHENTICATE, SO_BTH_ENCRYPT] {
            if setsockopt(s.0, SOL_RFCOMM as i32, what as i32, Some(&1u32.to_ne_bytes())) != 0 {
                return None;
            }
        }
        (connect(s.0, &to as *const _ as _, size_of_val(&to) as i32) == 0).then_some(s.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lines_have_an_end() {
        let mut from = "{}\nñ\nhalf".as_bytes();
        assert_eq!([next(&mut from), next(&mut from), next(&mut from)], [Some("{}".into()), Some("ñ".into()), None]);
        assert_eq!(next(&mut BufReader::new(std::io::repeat(b'x'))), None, "however much there is");
        assert_eq!(next(&mut &b"\xff\n"[..]), None);
    }
    #[test]
    #[ignore = "needs a phone"]
    fn phone_answers() {
        unsafe { WSAStartup(0x0202, &mut WSADATA::default()) };
        let all = phones();
        println!("{} phones", all.len());
        for (p, _) in all {
            let t = std::time::Instant::now();
            let s = call(p);
            println!("answers: {} after {:?}", s.is_some(), t.elapsed());
            if let Some(s) = s {
                let _ = s.set_read_timeout(Some(Duration::from_secs(8)));
                for line in BufReader::new(&s).lines().map_while(Result::ok).take(40) {
                    println!("{} bytes: {}", line.len(), line.chars().take(9).collect::<String>());
                }
            }
        }
    }
}
