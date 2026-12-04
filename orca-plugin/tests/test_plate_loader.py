import os
import sys

import pytest

from printspots_orca import plate_loader


windows_only = pytest.mark.skipif(sys.platform != "win32", reason="Windows window messages")


# _message makes the path absolute, so a drive-letter path stays as given only on Windows.
@windows_only
def test_message_escapes_windows_paths():
    message = plate_loader._message(r"C:\Users\A B\out.3mf")
    assert message == r'"printspots";"C:\\Users\\A B\\out.3mf"'


@pytest.mark.skipif(sys.platform == "win32", reason="POSIX paths")
def test_message_escapes_posix_paths():
    message = plate_loader._message('/tmp/a "b"\\c.3mf')
    assert message == r'"printspots";"/tmp/a \"b\"\\c.3mf"'


def test_copydata_payload_is_nul_terminated_utf16():
    assert plate_loader._copydata_payload('"a";"č"') == '"a";"č"\0'.encode("utf-16-le")


@pytest.fixture
def fake_orca_window():
    """A top-level window of this process that looks like OrcaSlicer's main frame to the
    sender: class "wxWindowNR", both hash properties set, and a WM_COPYDATA handler that
    decodes lpData the way OrcaSlicer does (NUL-terminated UTF-16, cbData ignored)."""
    import ctypes
    from ctypes import wintypes

    user32 = ctypes.WinDLL("user32", use_last_error=True)
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    LRESULT = ctypes.c_ssize_t
    WNDPROC = ctypes.WINFUNCTYPE(LRESULT, wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM)

    class WNDCLASSW(ctypes.Structure):
        _fields_ = [
            ("style", wintypes.UINT), ("lpfnWndProc", WNDPROC), ("cbClsExtra", ctypes.c_int),
            ("cbWndExtra", ctypes.c_int), ("hInstance", wintypes.HINSTANCE),
            ("hIcon", wintypes.HANDLE), ("hCursor", wintypes.HANDLE),
            ("hbrBackground", wintypes.HANDLE), ("lpszMenuName", wintypes.LPCWSTR),
            ("lpszClassName", wintypes.LPCWSTR),
        ]

    class COPYDATASTRUCT(ctypes.Structure):
        _fields_ = [("dwData", ctypes.c_size_t), ("cbData", wintypes.DWORD), ("lpData", ctypes.c_void_p)]

    user32.DefWindowProcW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
    user32.DefWindowProcW.restype = LRESULT
    user32.CreateWindowExW.argtypes = [
        wintypes.DWORD, wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.DWORD, ctypes.c_int,
        ctypes.c_int, ctypes.c_int, ctypes.c_int, wintypes.HWND, wintypes.HMENU,
        wintypes.HINSTANCE, wintypes.LPVOID,
    ]
    user32.CreateWindowExW.restype = wintypes.HWND
    user32.SetPropW.argtypes = [wintypes.HWND, wintypes.LPCWSTR, wintypes.HANDLE]
    user32.RemovePropW.argtypes = [wintypes.HWND, wintypes.LPCWSTR]
    user32.DestroyWindow.argtypes = [wintypes.HWND]
    user32.UnregisterClassW.argtypes = [wintypes.LPCWSTR, wintypes.HINSTANCE]
    kernel32.GetModuleHandleW.restype = wintypes.HMODULE

    received = []

    @WNDPROC
    def wndproc(hwnd, msg, wparam, lparam):
        if msg == plate_loader.WM_COPYDATA:
            data = ctypes.cast(lparam, ctypes.POINTER(COPYDATASTRUCT)).contents
            if data.dwData == 1:
                received.append(ctypes.wstring_at(data.lpData))
            return 1
        return user32.DefWindowProcW(hwnd, msg, wparam, lparam)

    instance = kernel32.GetModuleHandleW(None)
    window_class = WNDCLASSW(lpfnWndProc=wndproc, hInstance=instance, lpszClassName="wxWindowNR")
    if not user32.RegisterClassW(ctypes.byref(window_class)):
        pytest.skip(f"could not register the window class ({ctypes.get_last_error()})")
    hwnd = user32.CreateWindowExW(0, "wxWindowNR", "fake OrcaSlicer", 0, 0, 0, 10, 10,
                                  None, None, instance, None)
    assert hwnd
    try:
        yield hwnd, received, user32
    finally:
        for name in plate_loader.HASH_PROPS:
            user32.RemovePropW(hwnd, name)
        user32.DestroyWindow(hwnd)
        user32.UnregisterClassW("wxWindowNR", instance)


def _set_props(user32, hwnd):
    user32.SetPropW(hwnd, "Instance_Hash_Minor", 0x1234)
    user32.SetPropW(hwnd, "Instance_Hash_Major", 0x5678)


@windows_only
def test_send_win_delivers_message(fake_orca_window, tmp_path):
    hwnd, received, user32 = fake_orca_window
    _set_props(user32, hwnd)
    target = tmp_path / "složka s mezerou" / "out.3mf"
    target.parent.mkdir()
    target.write_bytes(b"")

    plate_loader.send_to_running_orca(str(target))

    assert received == [plate_loader._message(str(target))]


@windows_only
def test_send_win_needs_hash_properties(fake_orca_window, tmp_path):
    with pytest.raises(RuntimeError, match="main window was not found"):
        plate_loader.send_to_running_orca(str(tmp_path / "out.3mf"))


@windows_only
def test_main_window_ignores_other_processes(fake_orca_window):
    hwnd, _, user32 = fake_orca_window
    _set_props(user32, hwnd)
    loader_user32 = plate_loader._user32()
    assert plate_loader._is_main_window(loader_user32, hwnd, os.getpid())
    assert not plate_loader._is_main_window(loader_user32, hwnd, os.getpid() + 1)
