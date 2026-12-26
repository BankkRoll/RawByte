//! Who a sandboxed program is, and which folders it may use.
#![allow(
    unsafe_code,
    reason = "Windows offers tokens, profiles and access lists only as C functions"
)]

use std::{
    ffi::c_void,
    io,
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    path::Path,
    ptr::{null, null_mut},
};

use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, HANDLE, LocalFree},
    Security::{
        ACL, AccessCheck,
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            ConvertStringSidToSidW, SDDL_REVISION_1,
        },
        CreateRestrictedToken, DISABLE_MAX_PRIVILEGE, DeriveCapabilitySidsFromName,
        DuplicateTokenEx, FreeSid, GENERIC_MAPPING, GetSecurityDescriptorDacl, GetTokenInformation,
        Isolation::{
            CreateAppContainerProfile, DeleteAppContainerProfile,
            DeriveAppContainerSidFromAppContainerName,
        },
        PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES, SID_AND_ATTRIBUTES,
        SecurityIdentification, SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY,
        TOKEN_DEFAULT_DACL, TOKEN_DUPLICATE, TOKEN_GROUPS, TOKEN_INFORMATION_CLASS, TOKEN_QUERY,
        TOKEN_USER, TokenDefaultDacl, TokenImpersonation, TokenLogonSid, TokenUser,
    },
    Storage::FileSystem::CreateDirectoryW,
    System::{
        SystemServices::SE_GROUP_ENABLED,
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};

use super::wide::wide;

/// How many restricting SIDs [`restricted_token`] sets.
pub(super) const RESTRICTING: u32 = 4;

const EVERYONE: &str = "S-1-1-0";
const USERS: &str = "S-1-5-32-545";
const ADMINISTRATORS: &str = "S-1-5-32-544";
/// Lets Winsock and the C runtime read the settings of the computer. The restricting SIDs keep
/// the settings of the person out of reach.
const REGISTRY_READ: &str = "registryRead";

/// Turns the `BOOL` of a Windows function into a result.
pub(super) fn check(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn check_hresult(result: i32) -> io::Result<()> {
    if result < 0 {
        Err(io::Error::from_raw_os_error(result))
    } else {
        Ok(())
    }
}

/// Memory that Windows allocated with `LocalAlloc`.
struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: every `Local` holds a pointer that a Windows function returned for the caller
        // to free with `LocalFree`, and nothing uses it afterwards.
        unsafe { LocalFree(self.0) };
    }
}

/// An access list in the binary form that Windows reads.
pub(super) struct Descriptor(Local);

impl Descriptor {
    pub(super) fn parse(text: &str) -> io::Result<Self> {
        let text = wide(text)?;
        let mut out: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: `text` ends with a zero and `out` is valid for a pointer.
        check(unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &raw mut out,
                null_mut(),
            )
        })?;
        Ok(Self(Local(out)))
    }

    /// The form that functions take which create something. The result borrows from `self`.
    pub(super) fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: struct_size::<SECURITY_ATTRIBUTES>(),
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: 0,
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Windows structures are small"
)]
pub(super) const fn struct_size<T>() -> u32 {
    size_of::<T>() as u32
}

/// Access lists for everything that one run may touch.
pub(super) struct Rights {
    pub(super) outer: Descriptor,
    pub(super) program: Descriptor,
    pub(super) input: Descriptor,
    pub(super) work: Descriptor,
}

impl Rights {
    pub(super) fn owner_only() -> io::Result<Descriptor> {
        Descriptor::parse(&format!("D:P(A;OICI;FA;;;{})", user()?))
    }

    /// SECURITY: a program needs two grants, one to its package and one to a restricting SID. The
    /// second one here belongs to this run alone.
    /// Nothing in the working folder may be run, and its label allows writing from low integrity,
    /// which every `AppContainer` has.
    pub(super) fn for_package(package: &str) -> io::Result<Self> {
        const READ_RUN: &str = "0x1200a9";
        const READ: &str = "0x120089";
        const CHANGE_FILE: &str = "0x13019f";
        const CHANGE_FOLDER: &str = "0x1301ff";
        let (user, session) = (user()?, own_session(package)?);
        let owner = format!("D:P(A;OICI;FA;;;{user})");
        let grant = |flags: &str, rights: &str| {
            format!("(A;{flags};{rights};;;{package})(A;{flags};{rights};;;{session})")
        };
        Ok(Self {
            outer: Descriptor::parse(&format!("{owner}{}", grant("", READ_RUN)))?,
            program: Descriptor::parse(&format!("{owner}{}", grant("OICI", READ_RUN)))?,
            input: Descriptor::parse(&format!(
                "{owner}{}{}",
                grant("OIIO", READ),
                grant("CI", READ_RUN)
            ))?,
            work: Descriptor::parse(&format!(
                "{owner}{}{}S:(ML;OICI;NW;;;LW)",
                grant("OIIO", CHANGE_FILE),
                grant("CI", CHANGE_FOLDER)
            ))?,
        })
    }
}

/// The access list for something that only the engine and one run may open, such as a pipe.
pub(super) fn shared_with(package: &str, rights: &str) -> io::Result<Descriptor> {
    Descriptor::parse(&format!(
        "D:P(A;;GA;;;{user})(A;;{rights};;;{package})(A;;{rights};;;{session})S:(ML;;NW;;;LW)",
        user = user()?,
        session = own_session(package)?,
    ))
}

pub(super) fn create_folder(path: &Path, rights: &Descriptor) -> io::Result<()> {
    let path = wide(path)?;
    let attributes = rights.attributes();
    // SAFETY: `path` ends with a zero, and `attributes` borrows from `rights`, which lives longer
    // than the call.
    check(unsafe { CreateDirectoryW(path.as_ptr(), &raw const attributes) })
}

/// An open handle of the engine's own token.
fn own_token(access: u32) -> io::Result<OwnedHandle> {
    let mut token: HANDLE = null_mut();
    // SAFETY: the pseudo handle of this process is always valid, and `token` can hold a handle.
    check(unsafe { OpenProcessToken(GetCurrentProcess(), access, &raw mut token) })?;
    // SAFETY: the call succeeded, so `token` is an open handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}

/// Reads one fact about a token. `u64` keeps the buffer aligned for every structure.
pub(super) fn token_fact(token: RawHandle, class: TOKEN_INFORMATION_CLASS) -> io::Result<Vec<u64>> {
    let mut size = 0;
    // SAFETY: a null buffer of size zero only asks for the size.
    unsafe { GetTokenInformation(token, class, null_mut(), 0, &raw mut size) };
    let words = usize::try_from(size).unwrap_or_default().div_ceil(8);
    let mut buffer = vec![0_u64; words.max(1)];
    // SAFETY: the buffer has at least `size` writable bytes.
    check(unsafe {
        GetTokenInformation(
            token,
            class,
            buffer.as_mut_ptr().cast(),
            size,
            &raw mut size,
        )
    })?;
    Ok(buffer)
}

/// Whether a process with this token gets what is open to every `AppContainer`. A less privileged
/// one does not. Windows has a name for this fact but refuses to answer it, so this asks for
/// access instead.
pub(super) fn may_use_what_all_packages_may(token: RawHandle) -> io::Result<bool> {
    let open = Descriptor::parse("O:SYG:SYD:(A;;0x1;;;WD)(A;;0x1;;;AC)")?;
    let mut copy: HANDLE = null_mut();
    // SAFETY: the token is open and `copy` can hold a handle.
    check(unsafe {
        DuplicateTokenEx(
            token,
            TOKEN_QUERY,
            null(),
            SecurityIdentification,
            TokenImpersonation,
            &raw mut copy,
        )
    })?;
    // SAFETY: the call succeeded, so `copy` is an open handle that nothing else owns.
    let copy = unsafe { OwnedHandle::from_raw_handle(copy) };
    let mapping = GENERIC_MAPPING {
        GenericRead: 1,
        GenericWrite: 2,
        GenericExecute: 4,
        GenericAll: 7,
    };
    let mut used = [0_u64; 16];
    let mut size = struct_size::<[u64; 16]>();
    let (mut granted, mut is_granted) = (0, 0);
    // SAFETY: the descriptor and the token are valid during the call, and every result has room.
    check(unsafe {
        AccessCheck(
            open.0.0,
            copy.as_raw_handle(),
            1,
            &raw const mapping,
            used.as_mut_ptr().cast(),
            &raw mut size,
            &raw mut granted,
            &raw mut is_granted,
        )
    })?;
    Ok(is_granted != 0)
}

fn sid_text(sid: PSID) -> io::Result<String> {
    let mut text = null_mut();
    // SAFETY: callers pass a SID that Windows returned and that is still allocated.
    check(unsafe { ConvertSidToStringSidW(sid, &raw mut text) })?;
    let text = Local(text.cast());
    let start = text.0.cast::<u16>();
    let mut length = 0_usize;
    // SAFETY: the function returned a text that ends with a zero. Reading stops there.
    while unsafe { *start.add(length) } != 0 {
        length = length.saturating_add(1);
    }
    // SAFETY: the loop read exactly this many units, and `text` is freed after the copy.
    Ok(String::from_utf16_lossy(unsafe {
        std::slice::from_raw_parts(start, length)
    }))
}

/// The person who runs the engine.
pub(super) fn user() -> io::Result<String> {
    let token = own_token(TOKEN_QUERY)?;
    let buffer = token_fact(token.as_raw_handle(), TokenUser)?;
    // SAFETY: Windows filled the aligned buffer with a `TOKEN_USER`, whose SID lies in it too.
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    sid_text(user.User.Sid)
}

/// A second identity that only this run has, made from the numbers of its package.
///
/// It has the form of a sign-in session. Windows counts real ones up from zero with a first
/// number of zero, so no session of this computer has it.
fn own_session(package: &str) -> io::Result<String> {
    let mut numbers = package
        .strip_prefix("S-1-15-2-")
        .unwrap_or_default()
        .split('-');
    match (numbers.next(), numbers.next()) {
        (Some(first), Some(second)) if !["", "0"].contains(&first) => {
            Ok(format!("S-1-5-5-{first}-{second}"))
        }
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// The sign-in session of the engine.
fn sign_in_session() -> io::Result<String> {
    let token = own_token(TOKEN_QUERY)?;
    let buffer = token_fact(token.as_raw_handle(), TokenLogonSid)?;
    // SAFETY: Windows filled the aligned buffer with a `TOKEN_GROUPS`, whose SIDs lie in it too.
    let groups = unsafe { &*buffer.as_ptr().cast::<TOKEN_GROUPS>() };
    if groups.GroupCount == 0 {
        return Err(io::ErrorKind::NotFound.into());
    }
    let [group] = groups.Groups;
    sid_text(group.Sid)
}

/// A SID made from its text.
struct Sid(Local);

impl Sid {
    fn parse(text: &str) -> io::Result<Self> {
        let text = wide(text)?;
        let mut sid: PSID = null_mut();
        // SAFETY: `text` ends with a zero and `sid` can hold a pointer.
        check(unsafe { ConvertStringSidToSidW(text.as_ptr(), &raw mut sid) })?;
        Ok(Self(Local(sid)))
    }

    /// A capability by its name in the Windows documentation.
    fn capability(name: &str) -> io::Result<Self> {
        let name = wide(name)?;
        let (mut groups, mut group_count) = (null_mut(), 0);
        let (mut found, mut count) = (null_mut(), 0);
        // SAFETY: `name` ends with a zero, and the four places can hold the results.
        check(unsafe {
            DeriveCapabilitySidsFromName(
                name.as_ptr(),
                &raw mut groups,
                &raw mut group_count,
                &raw mut found,
                &raw mut count,
            )
        })?;
        let take = |list: *mut PSID, count: u32| -> Vec<Self> {
            let list = Local(list.cast());
            (0..usize::try_from(count).unwrap_or_default())
                // SAFETY: the function returned an array of this length. Each entry and the array
                // itself are freed exactly once, here and when the SIDs are dropped.
                .map(|index| Self(Local(unsafe { *list.0.cast::<PSID>().add(index) })))
                .collect()
        };
        drop(take(groups, group_count));
        take(found, count)
            .into_iter()
            .next()
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    fn entry(&self, attributes: i32) -> SID_AND_ATTRIBUTES {
        SID_AND_ATTRIBUTES {
            Sid: self.0.0,
            Attributes: attributes.cast_unsigned(),
        }
    }
}

/// The SID of an `AppContainer` in text form. It follows from the name.
pub(super) fn package_of(name: &str) -> io::Result<String> {
    let name = wide(name)?;
    let mut sid: PSID = null_mut();
    // SAFETY: `name` ends with a zero and `sid` can hold a pointer.
    check_hresult(unsafe {
        DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &raw mut sid)
    })?;
    let text = sid_text(sid);
    // SAFETY: the function above allocated `sid`, and nothing uses it afterwards.
    unsafe { FreeSid(sid) };
    text
}

pub(super) fn delete_profile(name: &str) -> bool {
    // SAFETY: the name ends with a zero. Windows accepts a profile that does not exist.
    wide(name).is_ok_and(|name| unsafe { DeleteAppContainerProfile(name.as_ptr()) } >= 0)
}

/// What a program may reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Network {
    None,
    OwnLoopback,
}

/// The token and `AppContainer` of one run.
pub(super) struct Identity {
    token: OwnedHandle,
    package: Sid,
    package_text: String,
    capabilities: Vec<Sid>,
    network: Network,
}

impl Identity {
    pub(super) fn create(name: &str, network: Network) -> io::Result<Self> {
        let package_text = package_of(name)?;
        create_profile(name)?;
        let capabilities = match network {
            Network::None => vec![Sid::capability(REGISTRY_READ)?],
            Network::OwnLoopback => Vec::new(),
        };
        Ok(Self {
            token: restricted_token(&package_text)?,
            package: Sid::parse(&package_text)?,
            package_text,
            capabilities,
            network,
        })
    }

    pub(super) fn token(&self) -> RawHandle {
        self.token.as_raw_handle()
    }

    pub(super) fn package(&self) -> &str {
        &self.package_text
    }

    pub(super) const fn is_less_privileged(&self) -> bool {
        matches!(self.network, Network::None)
    }

    pub(super) const fn capability_count(&self) -> usize {
        self.capabilities.len()
    }

    /// Calls `use_it` with the structure that puts a new process into the `AppContainer`.
    pub(super) fn with_capabilities<R>(
        &self,
        use_it: impl FnOnce(&SECURITY_CAPABILITIES) -> R,
    ) -> R {
        let mut entries: Vec<_> = self
            .capabilities
            .iter()
            .map(|sid| sid.entry(SE_GROUP_ENABLED))
            .collect();
        use_it(&SECURITY_CAPABILITIES {
            AppContainerSid: self.package.0.0,
            // Windows refuses a pointer to an empty list.
            Capabilities: if entries.is_empty() {
                null_mut()
            } else {
                entries.as_mut_ptr()
            },
            CapabilityCount: u32::try_from(entries.len()).unwrap_or_default(),
            Reserved: 0,
        })
    }

    /// Reads back whether a token has this identity.
    pub(super) fn matches(&self, package: PSID) -> bool {
        sid_text(package).is_ok_and(|text| text == self.package_text)
    }
}

fn create_profile(name: &str) -> io::Result<()> {
    let name = wide(name)?;
    let mut sid: PSID = null_mut();
    // SAFETY: the name ends with a zero and serves for all three texts. There are no
    // capabilities, and `sid` can hold a pointer.
    let result = unsafe {
        CreateAppContainerProfile(
            name.as_ptr(),
            name.as_ptr(),
            name.as_ptr(),
            null(),
            0,
            &raw mut sid,
        )
    };
    if !sid.is_null() {
        // SAFETY: the function allocated `sid`, and nothing uses it afterwards.
        unsafe { FreeSid(sid) };
    }
    // The name is random, so an existing profile was planted or left by a failure.
    if result == io_result_code(ERROR_ALREADY_EXISTS) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    check_hresult(result)
}

/// The `HRESULT` form of a Windows error.
const fn io_result_code(error: u32) -> i32 {
    (error | 0x8007_0000).cast_signed()
}

/// A copy of the engine's token without privileges, that passes an access check only if one of
/// four other identities passes it as well.
///
/// SECURITY: the person's own SID is not among them. This is what keeps the person's part of the
/// registry closed, which Windows otherwise shows to every `AppContainer`.
fn restricted_token(package: &str) -> io::Result<OwnedHandle> {
    let own =
        own_token(TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT)?;
    let session = own_session(package)?;
    let administrators = Sid::parse(ADMINISTRATORS)?;
    let refused = [administrators.entry(0)];
    let kept = [
        Sid::parse(EVERYONE)?,
        Sid::parse(USERS)?,
        // Programs that use windows do not start without the session of the person.
        Sid::parse(&sign_in_session()?)?,
        Sid::parse(&session)?,
    ];
    let restricting = kept.each_ref().map(|sid| sid.entry(0));
    let mut token: HANDLE = null_mut();
    // SAFETY: both lists have the stated lengths, and their SIDs live until the end of this
    // function. `token` can hold a handle.
    check(unsafe {
        CreateRestrictedToken(
            own.as_raw_handle(),
            DISABLE_MAX_PRIVILEGE,
            1,
            refused.as_ptr(),
            0,
            null(),
            RESTRICTING,
            restricting.as_ptr(),
            &raw mut token,
        )
    })?;
    // SAFETY: the call succeeded, so `token` is an open handle that nothing else owns.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };

    // What the program creates without its own access list, such as its threads, must be open to
    // itself. The default would name only the person, and the restricted token would be refused.
    let default = Descriptor::parse(&format!(
        "D:(A;;GA;;;SY)(A;;GA;;;{})(A;;GA;;;{session})(A;;GA;;;{package})",
        user()?
    ))?;
    let (mut present, mut defaulted) = (0, 0);
    let mut list: *mut ACL = null_mut();
    // SAFETY: the descriptor is valid, and the three places can hold the results. `list` then
    // points into the descriptor.
    check(unsafe {
        GetSecurityDescriptorDacl(
            default.0.0,
            &raw mut present,
            &raw mut list,
            &raw mut defaulted,
        )
    })?;
    let value = TOKEN_DEFAULT_DACL { DefaultDacl: list };
    // SAFETY: `value` has the stated size and points to a list inside `default`, which still
    // lives. Windows copies the list.
    check(unsafe {
        SetTokenInformation(
            token.as_raw_handle(),
            TokenDefaultDacl,
            (&raw const value).cast(),
            struct_size::<TOKEN_DEFAULT_DACL>(),
        )
    })?;
    Ok(token)
}
