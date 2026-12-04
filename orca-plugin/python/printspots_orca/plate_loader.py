"""Ask the OrcaSlicer process hosting this plugin to load a file.

OrcaSlicer has no plugin API for this. It does accept the "open these files" message a second
OrcaSlicer process would send it (D-Bus on Linux, a distributed notification on macOS,
WM_COPYDATA on Windows), so we send that message to our own process.
"""
import os
import re
import subprocess
import sys

BUS_PREFIX = "com.orcaslicer.OrcaSlicer.InstanceCheck.Object"
# The AppImage's library paths can break system tools started from inside it.
HOST_ONLY_ENV = ("LD_LIBRARY_PATH", "LD_PRELOAD", "PYTHONHOME", "PYTHONPATH")


def _dbus_send(*args):
    env = {key: value for key, value in os.environ.items() if key not in HOST_ONLY_ENV}
    result = subprocess.run(
        ["dbus-send", "--session", *args],
        env=env,
        capture_output=True,
        text=True,
        timeout=5,
    )
    if result.returncode != 0:
        raise RuntimeError(result.stderr.strip() or f"dbus-send exited with {result.returncode}")
    return result.stdout


def _bus_call(method, *args):
    return _dbus_send(
        "--print-reply",
        "--dest=org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        f"org.freedesktop.DBus.{method}",
        *args,
    )


def _own_bus_name():
    names = re.findall(rf'string "({re.escape(BUS_PREFIX)}\d+)"', _bus_call("ListNames"))
    for name in names:
        reply = _bus_call("GetConnectionUnixProcessID", f"string:{name}")
        match = re.search(r"uint32 (\d+)", reply)
        if match and int(match.group(1)) == os.getpid():
            return name
    raise RuntimeError("this OrcaSlicer's message listener was not found on the session bus")


def _escape(value):
    escaped = (
        value.replace("\\", "\\\\").replace('"', '\\"').replace("\r", "\\r").replace("\n", "\\n")
    )
    return f'"{escaped}"'


def _message(path):
    # The receiver skips the first entry, which is normally the sender's executable.
    return f"{_escape('printspots')};{_escape(os.path.abspath(path))}"


# --- macOS -------------------------------------------------------------------------------
# OrcaSlicer observes the distributed notification "OtherOrcaSlicerInstanceMessage<hash>",
# where <hash> is std::hash of its executable path. The same hash names the lock file
# "<data_dir>/cache/<hash>.lock" that the first instance keeps open and locked, so we look
# for that file among this process's open descriptors.

F_GETPATH = 50  # <sys/fcntl.h> on macOS
LOCK_NAME = re.compile(r"/cache/(\d+)\.lock$")


def _own_instance_hash_mac():
    import fcntl

    for entry in os.listdir("/dev/fd"):
        try:
            fd = int(entry)
            raw = fcntl.fcntl(fd, F_GETPATH, b"\0" * 1024)
        except (ValueError, OSError):
            continue
        match = LOCK_NAME.search(raw.split(b"\0", 1)[0].decode("utf-8", "replace"))
        if match:
            return match.group(1)
    raise RuntimeError("this OrcaSlicer's instance lock file was not found")


def _post_distributed_notification(name, data):
    import ctypes
    from ctypes import c_bool, c_char_p, c_void_p

    objc = ctypes.cdll.LoadLibrary("/usr/lib/libobjc.A.dylib")
    ctypes.cdll.LoadLibrary("/System/Library/Frameworks/Foundation.framework/Foundation")
    objc.objc_getClass.restype = c_void_p
    objc.objc_getClass.argtypes = [c_char_p]
    objc.sel_registerName.restype = c_void_p
    objc.sel_registerName.argtypes = [c_char_p]

    def send(receiver, selector, *args, argtypes=()):
        fn = ctypes.CFUNCTYPE(c_void_p, c_void_p, c_void_p, *argtypes)(
            ctypes.cast(objc.objc_msgSend, c_void_p).value
        )
        return fn(receiver, objc.sel_registerName(selector), *args)

    def cls(name):
        return objc.objc_getClass(name)

    def nsstring(text):
        return send(cls(b"NSString"), b"stringWithUTF8String:", text.encode("utf-8"),
                    argtypes=(c_char_p,))

    user_info = send(cls(b"NSDictionary"), b"dictionaryWithObject:forKey:",
                     nsstring(data), nsstring("data"), argtypes=(c_void_p, c_void_p))
    center = send(cls(b"NSDistributedNotificationCenter"), b"defaultCenter")
    send(center, b"postNotificationName:object:userInfo:deliverImmediately:",
         nsstring(name), None, user_info, True,
         argtypes=(c_void_p, c_void_p, c_void_p, c_bool))


def _send_mac(path):
    instance_hash = _own_instance_hash_mac()
    _post_distributed_notification(f"OtherOrcaSlicerInstanceMessage{instance_hash}", _message(path))


# --- Windows -----------------------------------------------------------------------------
# A second OrcaSlicer finds the main window by class "wxWindowNR" and the window properties
# "Instance_Hash_Minor"/"Instance_Hash_Major" (the low and high 32 bits of a hash we cannot
# reproduce), then sends WM_COPYDATA with dwData 1 and the message as a NUL-terminated UTF-16
# string. The receiver (registered for all wx windows) only reads lpData and posts the paths
# to the GUI. We pick the window of this process that carries the properties instead of
# comparing the hash.

WINDOW_CLASS = "wxWindowNR"
HASH_PROPS = ("Instance_Hash_Minor", "Instance_Hash_Major")
WM_COPYDATA = 0x004A
COPYDATA_OPEN_FILES = 1
SMTO_ABORTIFHUNG = 0x0002
SEND_TIMEOUT_MS = 5000


def _copydata_payload(message):
    """The bytes OrcaSlicer's sender puts in lpData: UTF-16LE with a terminating NUL."""
    return (message + "\0").encode("utf-16-le")


def _is_main_window(user32, hwnd, pid):
    """Whether `hwnd` is the OrcaSlicer main frame of process `pid`."""
    import ctypes
    from ctypes import wintypes

    owner = wintypes.DWORD()
    user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
    if owner.value != pid:
        return False
    class_name = ctypes.create_unicode_buffer(256)
    if not user32.GetClassNameW(hwnd, class_name, 256) or class_name.value != WINDOW_CLASS:
        return False
    return all(user32.GetPropW(hwnd, name) for name in HASH_PROPS)


def _user32():
    import ctypes
    from ctypes import wintypes

    user32 = ctypes.WinDLL("user32", use_last_error=True)
    user32.EnumWindows.argtypes = [ctypes.c_void_p, wintypes.LPARAM]
    user32.EnumWindows.restype = wintypes.BOOL
    user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
    user32.GetWindowThreadProcessId.restype = wintypes.DWORD
    user32.GetClassNameW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
    user32.GetClassNameW.restype = ctypes.c_int
    user32.GetPropW.argtypes = [wintypes.HWND, wintypes.LPCWSTR]
    user32.GetPropW.restype = wintypes.HANDLE
    user32.SendMessageTimeoutW.argtypes = [
        wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM,
        wintypes.UINT, wintypes.UINT, ctypes.POINTER(ctypes.c_size_t),
    ]
    user32.SendMessageTimeoutW.restype = wintypes.LPARAM
    return user32


def _own_main_window_win(user32, pid):
    import ctypes
    from ctypes import wintypes

    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def visit(hwnd, _lparam):
        if _is_main_window(user32, hwnd, pid):
            found.append(hwnd)
            return False
        return True

    user32.EnumWindows(visit, 0)
    if not found:
        raise RuntimeError("this OrcaSlicer's main window was not found")
    return found[0]


def _send_win(path):
    import ctypes
    from ctypes import wintypes

    class COPYDATASTRUCT(ctypes.Structure):
        _fields_ = [
            ("dwData", ctypes.c_size_t),  # ULONG_PTR
            ("cbData", wintypes.DWORD),
            ("lpData", ctypes.c_void_p),
        ]

    user32 = _user32()
    hwnd = _own_main_window_win(user32, os.getpid())
    raw = _copydata_payload(_message(path))
    payload = ctypes.create_string_buffer(raw, len(raw))
    data = COPYDATASTRUCT(COPYDATA_OPEN_FILES, len(raw), ctypes.cast(payload, ctypes.c_void_p))
    result = ctypes.c_size_t()
    # SendMessageTimeout: a plain SendMessage would block forever if the window's thread
    # were waiting on us.
    if not user32.SendMessageTimeoutW(
        hwnd, WM_COPYDATA, 0, ctypes.addressof(data),
        SMTO_ABORTIFHUNG, SEND_TIMEOUT_MS, ctypes.byref(result),
    ):
        raise RuntimeError(
            f"OrcaSlicer did not accept the file (error {ctypes.get_last_error()})"
        )


# --- Linux -------------------------------------------------------------------------------

def send_to_running_orca(path):
    if sys.platform == "darwin":
        return _send_mac(path)
    if sys.platform == "win32":
        return _send_win(path)
    if not sys.platform.startswith("linux"):
        raise RuntimeError(f"not implemented on {sys.platform} yet")

    name = _own_bus_name()
    instance = name[len(BUS_PREFIX):]
    message = _message(path)
    _dbus_send(
        "--type=method_call",
        f"--dest={name}",
        f"/com/orcaslicer/OrcaSlicer/InstanceCheck/Object{instance}",
        f"{name}.AnotherInstance",
        f"string:{message}",
    )
