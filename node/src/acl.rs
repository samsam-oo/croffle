//! Owner-only access lists for the state directory and file on Windows.
//!
//! The standard library cannot read or write Windows access lists, and the
//! crate forbids `unsafe` code, so the node runs a fixed script in the
//! system's Windows PowerShell (`%SystemRoot%\System32\WindowsPowerShell\
//! v1.0\powershell.exe`, without profiles or prompts) through .NET's
//! `System.Security.AccessControl`. The script is a constant passed with
//! `-EncodedCommand`; the path reaches it only through the
//! `CROFFLE_ACL_PATH` variable and is never part of the code. It:
//!
//! - in `create` mode, creates the directory with a protected access list
//!   (nothing inherited) owned by the current user that grants only that
//!   user full control, inherited by new files;
//! - then refuses a reparse point (symbolic link, junction, or any other),
//!   an owner other than the current user, `SYSTEM`, or `Administrators`,
//!   and any allow rule for anyone else.
//!
//! Anything else, including a missing or locked-down PowerShell (such as
//! constrained language mode), fails closed.

/// The check, run by Windows PowerShell 5.1 (.NET Framework). Exit status 3
/// means a reparse point, 4 a foreign owner or grant, 0 with `ok` passed.
const SCRIPT: &str = r"$ErrorActionPreference = 'Stop'
$path = $env:CROFFLE_ACL_PATH
$sidType = [System.Security.Principal.SecurityIdentifier]
$me = [System.Security.Principal.WindowsIdentity]::GetCurrent().User
$trusted = @($me.Value, 'S-1-5-18', 'S-1-5-32-544')
if ($env:CROFFLE_ACL_MODE -eq 'create') {
    $security = New-Object System.Security.AccessControl.DirectorySecurity
    $security.SetAccessRuleProtection($true, $false)
    $security.SetOwner($me)
    $rule = New-Object System.Security.AccessControl.FileSystemAccessRule($me, 'FullControl', 'ContainerInherit, ObjectInherit', 'None', 'Allow')
    $security.AddAccessRule($rule)
    [void][System.IO.Directory]::CreateDirectory($path, $security)
}
$item = Get-Item -LiteralPath $path -Force
if ($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) { exit 3 }
$acl = $item.GetAccessControl()
if ($trusted -notcontains $acl.GetOwner($sidType).Value) { exit 4 }
foreach ($entry in $acl.GetAccessRules($true, $true, $sidType)) {
    if ($entry.AccessControlType -eq 'Allow' -and $trusted -notcontains $entry.IdentityReference.Value) { exit 4 }
}
'ok'
";

/// A state path that is a link, junction, or other reparse point.
#[cfg(windows)]
pub(crate) const LINKED: &str = "the state file and its directory must not be links or junctions";

/// A state path that someone other than the user may access.
#[cfg(windows)]
pub(crate) const LOOSE: &str = "the state file and its directory must be accessible only by your \
                                user (SYSTEM and Administrators may stay); remove the other \
                                entries under Properties > Security, or move it away";

#[cfg(windows)]
const UNVERIFIED: &str = "could not set or verify the owner-only access list with Windows \
                          PowerShell, which must be available in full language mode";

/// What [`check`] does with its path.
#[cfg(windows)]
#[derive(Clone, Copy)]
pub(crate) enum Mode {
    /// Create a private directory unless it exists, then check it.
    CreateDir,
    /// Check an existing directory or file.
    Existing,
}

/// The system's Windows PowerShell, about to run `script`: a constant that
/// takes its values only from environment variables.
#[cfg(windows)]
pub(crate) fn powershell(script: &str) -> Option<std::process::Command> {
    let system = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .filter(|root| root.is_absolute())?;
    let mut command =
        std::process::Command::new(system.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    command
        .env_remove(crate::update::CONTROL_ENV)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-EncodedCommand",
        ])
        .arg(encoded(script));
    Some(command)
}

/// Creates or checks `path` as described in the module docs.
#[cfg(windows)]
pub(crate) fn check(path: &std::path::Path, mode: Mode) -> Result<(), &'static str> {
    use std::process::Stdio;
    let output = powershell(SCRIPT)
        .ok_or(UNVERIFIED)?
        .env("CROFFLE_ACL_PATH", path)
        .env(
            "CROFFLE_ACL_MODE",
            match mode {
                Mode::CreateDir => "create",
                Mode::Existing => "check",
            },
        )
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| UNVERIFIED)?;
    match output.status.code() {
        Some(0) if output.stdout.trim_ascii() == b"ok" => Ok(()),
        Some(3) => Err(LINKED),
        Some(4) => Err(LOOSE),
        _ => Err(UNVERIFIED),
    }
}

/// Whether `metadata`, from `symlink_metadata`, is a reparse point: a
/// symbolic link, a junction, or another kind.
#[cfg(windows)]
pub(crate) fn is_reparse(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

/// `script` as PowerShell's `-EncodedCommand` wants it: Base64 of UTF-16LE.
pub(crate) fn encoded(script: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = chunk.iter().enumerate().fold(0u32, |group, (index, byte)| {
            group | u32::from(*byte) << (16 - 8 * index)
        });
        for index in 0..4 {
            if index <= chunk.len() {
                let sextet = (group >> (18 - 6 * index)) & 0x3f;
                text.push(char::from(ALPHABET[sextet as usize]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{SCRIPT, encoded};

    #[test]
    fn scripts_are_encoded_as_base64_utf16le() {
        for (script, expected) in [
            ("", ""),
            ("o", "bwA="),
            ("ok", "bwBrAA=="),
            ("ok!", "bwBrACEA"),
            ("é€", "6QCsIA=="),
        ] {
            assert_eq!(encoded(script), expected, "{script:?}");
        }
        assert!(
            encoded(SCRIPT).len() < 30_000,
            "fits a Windows command line"
        );
    }
}
