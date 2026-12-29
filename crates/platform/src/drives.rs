//! Drives on a USB port or in a card reader: which there are, and letting go of them.
use crate::stats::{ask, drive_number, volume, Disk};
use crate::util::text;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Ioctl::*;

/// Those that are connected and can be read.
pub fn list() -> Vec<Disk> {
    let mask = unsafe { GetLogicalDrives() };
    let letters = (0..26u8).filter(|i| mask >> i & 1 != 0).map(|i| (b'A' + i) as char);
    letters.filter(|l| portable(*l)).filter_map(volume).collect()
}
/// Is it connected in a way that is meant to be undone? How the drive calls itself says less: large ones look built in.
fn portable(letter: char) -> bool {
    let q = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, ..Default::default() };
    ask::<_, STORAGE_DEVICE_DESCRIPTOR>(&format!(r"\\.\{letter}:"), IOCTL_STORAGE_QUERY_PROPERTY, Some(&q)).is_some_and(|d| [BusTypeUsb, BusTypeSd, BusTypeMmc].contains(&d.BusType))
}

/// Finish what is still to be written and let go of the drive, so that it can be unplugged. `false`: something still uses it.
pub fn eject(letter: char) -> bool {
    let Some(disk) = device(letter) else { return false };
    let (mut port, mut veto, mut name) = (0u32, PNP_VETO_TYPE::default(), [0u16; 260]);
    unsafe {
        // What is plugged in is the device the disk is part of. With a place for the name Windows shows no message of its own.
        CM_Get_Parent(&mut port, disk, 0) == CR_SUCCESS && CM_Request_Device_EjectW(port, Some(&mut veto), Some(&mut name), 0) == CR_SUCCESS && veto == PNP_VetoTypeUnknown
    }
}
/// The disk this letter is on, as the list of devices has it.
fn device(letter: char) -> Option<u32> {
    let number = drive_number(&format!(r"\\.\{letter}:"))?;
    unsafe {
        let all = SetupDiGetClassDevsW(Some(&GUID_DEVINTERFACE_DISK), None, None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE).ok()?;
        let found = (0..).map_while(|n| interface(all, n)).find(|(path, _)| drive_number(path) == Some(number));
        let _ = SetupDiDestroyDeviceInfoList(all);
        found.map(|f| f.1)
    }
}
/// The path of one of these disks, and its number among the devices. `None`: there are no more.
unsafe fn interface(all: HDEVINFO, n: u32) -> Option<(String, u32)> {
    unsafe {
        let mut i = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
        SetupDiEnumDeviceInterfaces(all, None, &GUID_DEVINTERFACE_DISK, n, &mut i).ok()?;
        let mut info = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
        // The size of the fixed part, and right after it the path.
        let mut buf = [0u32; 512];
        buf[0] = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
        SetupDiGetDeviceInterfaceDetailW(all, &i, Some(buf.as_mut_ptr() as _), size_of_val(&buf) as u32, None, Some(&mut info)).ok()?;
        let path = std::slice::from_raw_parts(buf.as_ptr().add(1) as *const u16, (buf.len() - 1) * 2);
        Some((text(path), info.DevInst))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "needs a real disk"]
    fn finds_the_device_of_a_disk() {
        println!("{:?}", list());
        assert!(device('C').is_some() && device('?').is_none());
        assert!(!portable('C'));
    }
}
