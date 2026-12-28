"""Compile the browser's Docker profile for a native, capability-free service."""

import errno
import json
import platform
import sys

import seccomp


ARCH = {"x86_64": "amd64", "aarch64": "arm64"}[platform.machine()]
OPS = {
    "SCMP_CMP_EQ": seccomp.EQ,
    "SCMP_CMP_LT": seccomp.LT,
    "SCMP_CMP_MASKED_EQ": seccomp.MASKED_EQ,
}


def applies(rule):
    include = rule.get("includes", {})
    exclude = rule.get("excludes", {})
    if include.keys() - {"arches", "caps", "minKernel"} or exclude.keys() - {"arches", "caps"}:
        raise ValueError(f"Unsupported seccomp condition: {rule}")
    # No capabilities match either list. The build kernel cannot vouch for
    # the host kernel, so omit the conditional ptrace/process_vm grant.
    if include.get("caps") or "minKernel" in include:
        return False
    if "arches" in include and ARCH not in include["arches"]:
        return False
    return ARCH not in exclude.get("arches", ())


profile = json.load(sys.stdin)
if profile["defaultAction"] != "SCMP_ACT_ERRNO" or profile["defaultErrnoRet"] != errno.EPERM:
    raise ValueError("Expected a default-deny browser profile")

# Do not add the compatibility ABIs from archMap: libseccomp rejects foreign
# architectures by default. Only the image's native programs need to run.
policy = seccomp.SyscallFilter(seccomp.ERRNO(errno.EPERM))
for rule in profile["syscalls"]:
    if rule.keys() - {"names", "action", "args", "includes", "excludes", "errnoRet", "comment"}:
        raise ValueError(f"Unsupported seccomp rule: {rule}")
    if not applies(rule):
        continue
    if rule["action"] == "SCMP_ACT_ALLOW":
        action = seccomp.ALLOW
    elif rule["action"] == "SCMP_ACT_ERRNO":
        action = seccomp.ERRNO(rule["errnoRet"])
    else:
        raise ValueError(f"Unsupported seccomp action: {rule}")
    args = [
        seccomp.Arg(arg["index"], OPS[arg["op"]], arg["value"], arg.get("valueTwo", 0))
        for arg in rule.get("args", ())
    ]
    for name in rule["names"]:
        number = seccomp.resolve_syscall(seccomp.Arch.NATIVE, name)
        # Obsolete and non-native names without a syscall number stay denied.
        if number < 0 and action == seccomp.ALLOW:
            continue
        policy.add_rule_exactly(action, number, *args)

policy.export_bpf(sys.stdout.buffer)
