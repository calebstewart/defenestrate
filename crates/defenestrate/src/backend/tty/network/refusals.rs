//! Access points that refuse a password, as the kernel hears it.
//!
//! With WPA3 the access point says so at once. NetworkManager does not pass that on: it tries
//! for 25 seconds, and then has not found the network. The kernel tells everybody who listens
//! (nl80211, over generic netlink), and that takes no rights. Nothing here changes anything.

use rustix::{
    io::Errno,
    net::{
        AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType, bind, netdevice,
        netlink::{self, SocketAddrNetlink},
        recvfrom, send, socket, socket_with,
    },
};
use std::{
    io,
    os::fd::{AsRawFd, OwnedFd},
};

/// The hardware address of an access point.
type Address = [u8; 6];

/// An access point refused a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    pub by: Address,
    /// What the kernel calls the device that heard it.
    pub index: u32,
}

/// What the kernel calls the device with this name.
pub fn index(name: &str) -> Option<u32> {
    let any = socket(AddressFamily::INET, SocketType::DGRAM, None).ok()?;
    netdevice::name_to_index(any, name).ok()
}

/// Generic netlink's own family, where others are looked up by their names.
const CONTROL: u16 = 16;
const GET_FAMILY: u8 = 3;
const FAMILY_ID: u16 = 1;
const FAMILY_NAME: u16 = 2;
const GROUPS: u16 = 7;
const GROUP_NAME: u16 = 1;
const GROUP_ID: u16 = 2;
/// Of nl80211: an access point has answered, and its answer as it came over the air.
const AUTHENTICATE: u8 = 37;
const DEVICE: u16 = 3;
const FRAME: u16 = 51;
/// Of 802.11: such an answer, WPA3's way to authenticate (SAE), and that it came out wrong.
const AUTHENTICATION: u8 = 0xb0;
const SAE: u16 = 3;
const CHALLENGE_FAILURE: u16 = 15;

const REQUEST: u16 = 1;
/// A netlink header, and the generic one after it.
const HEADER: usize = 16;
const HEADERS: usize = HEADER + 4;

fn short(all: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_ne_bytes(all.get(at..at + 2)?.try_into().ok()?))
}

/// What this message says: its type, its command and its attributes.
fn message(all: &[u8]) -> Option<(u16, u8, &[u8])> {
    let long = u32::from_ne_bytes(all.get(..4)?.try_into().ok()?) as usize;
    let all = all.get(..long)?;
    Some((short(all, 4)?, *all.get(HEADER)?, all.get(HEADERS..)?))
}

/// The attributes one after another, by their number.
fn attributes(mut all: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    std::iter::from_fn(move || {
        let long = usize::from(short(all, 0)?);
        // The two highest bits say how it is written.
        let (number, value) = (short(all, 2)? & 0x3fff, all.get(4..long)?);
        all = all.get(long.next_multiple_of(4)..).unwrap_or_default();
        Some((number, value))
    })
}

fn find(all: &[u8], number: u16) -> Option<&[u8]> {
    attributes(all).find_map(|(one, value)| (one == number).then_some(value))
}

/// Ask which number this family has.
fn question(family: &str) -> Vec<u8> {
    let long = 4 + family.len() + 1;
    let whole = HEADERS + long.next_multiple_of(4);
    let mut all = Vec::with_capacity(whole);
    all.extend((whole as u32).to_ne_bytes());
    all.extend(CONTROL.to_ne_bytes());
    all.extend(REQUEST.to_ne_bytes());
    // Its number, and whose it is: the kernel knows.
    all.extend([0; 8]);
    all.extend([GET_FAMILY, 1, 0, 0]);
    all.extend((long as u16).to_ne_bytes());
    all.extend(FAMILY_NAME.to_ne_bytes());
    all.extend(family.as_bytes());
    all.resize(whole, 0);
    all
}

/// The number of the family, and of this group in it.
fn answer(all: &[u8], group: &str) -> Option<(u16, u32)> {
    let (CONTROL, _, family) = message(all)? else {
        return None;
    };
    let named = |one: &&[u8]| {
        find(one, GROUP_NAME).is_some_and(|name| name.strip_suffix(&[0]) == Some(group.as_bytes()))
    };
    let mut groups = attributes(find(family, GROUPS)?).map(|(_, one)| one);
    let number = find(groups.find(named)?, GROUP_ID)?;
    Some((
        short(find(family, FAMILY_ID)?, 0)?,
        u32::from_ne_bytes(number.try_into().ok()?),
    ))
}

/// Who refused a password, if this message says so.
fn refusal(all: &[u8], family: u16) -> Option<Refusal> {
    let (from, AUTHENTICATE, has) = message(all)? else {
        return None;
    };
    let frame = find(has, FRAME).filter(|_| from == family)?;
    // On the air the lower byte comes first.
    let word = |at: usize| Some(u16::from_le_bytes(frame.get(at..at + 2)?.try_into().ok()?));
    let refused =
        *frame.first()? == AUTHENTICATION && word(24)? == SAE && word(28)? == CHALLENGE_FAILURE;
    let by = frame.get(16..22)?.try_into().ok()?;
    let index = u32::from_ne_bytes(find(has, DEVICE)?.try_into().ok()?);
    refused.then_some(Refusal { by, index })
}

/// A socket on which the kernel says what access points answer, and the family that it is of.
fn open() -> io::Result<(OwnedFd, u16)> {
    let kind = (AddressFamily::NETLINK, SocketType::RAW);
    let socket = socket_with(kind.0, kind.1, SocketFlags::CLOEXEC, Some(netlink::GENERIC))?;
    bind(&socket, &SocketAddrNetlink::new(0, 0))?;
    send(&socket, &question("nl80211"), SendFlags::empty())?;
    let mut room = vec![0; 1 << 16];
    let (_, long, _) = recvfrom(&socket, &mut *room, RecvFlags::empty())?;
    let none = || io::Error::new(io::ErrorKind::Unsupported, "the kernel has no Wi-Fi");
    let (family, group) = answer(&room[..long.min(room.len())], "mlme").ok_or_else(none)?;
    // SAFETY: the option is a `u32` that lives until the call is over, and as long as we say.
    let joined = unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            libc::SOL_NETLINK,
            libc::NETLINK_ADD_MEMBERSHIP,
            (&raw const group).cast(),
            size_of::<u32>() as libc::socklen_t,
        )
    };
    if joined != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((socket, family))
}

/// Say who refuses, for as long as `tell` is true.
pub fn listen(tell: impl Fn(Refusal) -> bool) -> io::Result<()> {
    let (socket, family) = open()?;
    let mut room = vec![0; 1 << 16];
    loop {
        let (long, from) = match recvfrom(&socket, &mut *room, RecvFlags::empty()) {
            Ok((_, long, from)) => (long.min(room.len()), from),
            // There was more than we could read in time. What comes next counts as much.
            Err(Errno::NOBUFS | Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
        };
        let from = from.and_then(|from| SocketAddrNetlink::try_from(from).ok());
        if from.is_none_or(|from| from.pid() != 0) {
            // Not the kernel.
            continue;
        }
        if refusal(&room[..long], family).is_some_and(|who| !tell(who)) {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAMILY: u16 = 41;
    const WHO: Address = [2, 0, 0, 0, 0, 7];

    fn attribute(number: u16, value: &[u8]) -> Vec<u8> {
        let mut all = Vec::from((4 + value.len() as u16).to_ne_bytes());
        all.extend(number.to_ne_bytes());
        all.extend(value);
        all.resize(all.len().next_multiple_of(4), 0);
        all
    }

    fn says(family: u16, command: u8, has: &[u8]) -> Vec<u8> {
        let mut all = Vec::from(((HEADERS + has.len()) as u32).to_ne_bytes());
        all.extend(family.to_ne_bytes());
        all.extend([0; 10]);
        all.extend([command, 1, 0, 0]);
        all.extend(has);
        all
    }

    /// As 802.11 has it.
    fn frame(kind: u8, way: u16, status: u16) -> Vec<u8> {
        let mut all = vec![kind, 0, 0, 0];
        all.extend([9; 6]);
        all.extend(WHO);
        all.extend(WHO);
        all.extend([0; 2]);
        for word in [way, 2, status] {
            all.extend(word.to_le_bytes());
        }
        all
    }

    #[test]
    fn only_a_wrong_password_is_a_refusal() {
        let heard = |family, command, frame: &[u8]| {
            // Its device comes first.
            let has = [
                attribute(DEVICE, &3u32.to_ne_bytes()),
                attribute(FRAME, frame),
            ]
            .concat();
            refusal(&says(family, command, &has), FAMILY)
        };
        let wrong = frame(AUTHENTICATION, SAE, CHALLENGE_FAILURE);
        assert_eq!(
            heard(FAMILY, AUTHENTICATE, &wrong),
            Some(Refusal { by: WHO, index: 3 })
        );
        assert_eq!(heard(FAMILY + 1, AUTHENTICATE, &wrong), None);
        assert_eq!(heard(FAMILY, AUTHENTICATE + 1, &wrong), None);
        for other in [
            frame(AUTHENTICATION, SAE, 0),
            // It is busy.
            frame(AUTHENTICATION, SAE, 17),
            frame(AUTHENTICATION, 0, CHALLENGE_FAILURE),
            frame(0xc0, SAE, CHALLENGE_FAILURE),
        ] {
            assert_eq!(heard(FAMILY, AUTHENTICATE, &other), None);
        }
        // Cut off anywhere, it says nothing and breaks nothing.
        for long in 0..wrong.len() {
            assert_eq!(heard(FAMILY, AUTHENTICATE, &wrong[..long]), None);
        }
        let whole = {
            let has = [
                attribute(DEVICE, &3u32.to_ne_bytes()),
                attribute(FRAME, &wrong),
            ];
            says(FAMILY, AUTHENTICATE, &has.concat())
        };
        assert!(refusal(&whole, FAMILY).is_some());
        for long in 0..whole.len() {
            assert_eq!(refusal(&whole[..long], FAMILY), None);
        }
    }

    #[test]
    fn it_finds_the_group() {
        let group = |name: &[u8], number: u32| {
            let has = [
                attribute(GROUP_NAME, name),
                attribute(GROUP_ID, &number.to_ne_bytes()),
            ];
            attribute(1, &has.concat())
        };
        let groups = [group(b"scan\0", 22), group(b"mlme\0", 24)].concat();
        let has = [
            attribute(FAMILY_NAME, b"nl80211\0"),
            attribute(FAMILY_ID, &FAMILY.to_ne_bytes()),
            attribute(GROUPS, &groups),
        ];
        let all = says(CONTROL, 1, &has.concat());
        assert_eq!(answer(&all, "mlme"), Some((FAMILY, 24)));
        assert_eq!(answer(&all, "ml"), None);
        // It is an error that there is none.
        assert_eq!(answer(&says(2, 0, &[0; 4]), "mlme"), None);
    }

    /// It only listens, but only a computer with Wi-Fi has it.
    #[test]
    #[ignore = "needs a kernel with Wi-Fi"]
    fn the_real_kernel_lets_us_listen() {
        open().unwrap();
    }
}
