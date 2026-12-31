"""Drives the real program in an isolated, invisible GNOME session.

Usage: tests/gui/run.sh OUTPUT_FOLDER (it prepares the isolated session).
Needs mutter and PyGObject. The debug build must exist.
"""

import os
import random
import re
import shutil
import subprocess
import sys
import time
from contextlib import contextmanager
from pathlib import Path

import gi

gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, GdkPixbuf, Gio, GLib  # noqa: E402

import accessible  # noqa: E402

PROGRAM = Path(__file__).parents[2] / "target/debug/scrptor"
OUT = Path(sys.argv[1])
START = '#set page(paper: "a4")\n#set text(lang: "en")\n\n= Trial\n\nFirst paragraph.\n\n#outline()\n'


class Session:
    def __init__(self) -> None:
        self.env = os.environ | {
            "WAYLAND_DISPLAY": "test-0",
            "GSETTINGS_BACKEND": "memory",
            "GDK_BACKEND": "wayland",
            # Mutter alone, without IBus, does not compose accents.
            "GTK_IM_MODULE": "gtk-im-context-simple",
            "SCRPTOR_SNAPSHOT": str(OUT / "window.png"),
        }
        self.mutter = subprocess.Popen(
            ["mutter", "--headless", "--wayland", "--no-x11", "--wayland-display", "test-0",
             "--virtual-monitor", "1100x1000"],
            env=self.env, stderr=open(OUT / "mutter.log", "w"),
        )
        self.bus = Gio.bus_get_sync(Gio.BusType.SESSION)
        for _ in range(100):
            time.sleep(0.1)
            try:
                path = self.call("/org/gnome/Mutter/RemoteDesktop", "", "CreateSession")[0]
                break
            except GLib.Error:
                continue
        self.path = path
        self.remote("Start")

    def call(self, path, interface, method, args=None):
        name = "org.gnome.Mutter.RemoteDesktop"
        return self.bus.call_sync(name, path, name + interface, method, args, None, 0, 5000, None).unpack()

    def remote(self, method, args=None):
        return self.call(self.path, ".Session", method, args)

    def window_of(self, program: subprocess.Popen) -> tuple[str, str]:
        """Where the commands of its window are on the bus."""
        def ask(method: str, args=None):
            name = "org.freedesktop.DBus"
            return self.bus.call_sync(name, "/org/freedesktop/DBus", name, method, args, None, 0, 5000, None).unpack()[0]

        for name in ask("ListNames"):
            if name.startswith(":") and ask("GetConnectionUnixProcessID", GLib.Variant("(s)", (name,))) == program.pid:
                return name, "/io/github/mantamburini/Scrptor/window/1"
        raise AssertionError("not on the bus")

    def key(self, *names: str) -> None:
        values = [Gdk.keyval_from_name(n) for n in names]
        for v in values:
            self.remote("NotifyKeyboardKeysym", GLib.Variant("(ub)", (v, True)))
        for v in reversed(values):
            self.remote("NotifyKeyboardKeysym", GLib.Variant("(ub)", (v, False)))
        time.sleep(0.02)

    def hold(self, *names: str) -> None:
        """Like a finger: menus are refused if the key is already up."""
        values = [Gdk.keyval_from_name(n) for n in names]
        for down in (True, False):
            for v in values if down else reversed(values):
                self.remote("NotifyKeyboardKeysym", GLib.Variant("(ub)", (v, down)))
            time.sleep(0.15)

    def type(self, text: str) -> None:
        for ch in text:
            self.key(Gdk.keyval_name(Gdk.unicode_to_keyval(ord(ch))))

    def click(self, x: float, y: float, button: int = 0x110) -> None:
        for dx, dy in [(-5000, -5000), (x, y)]:
            self.remote("NotifyPointerMotionRelative", GLib.Variant("(dd)", (dx, dy)))
            time.sleep(0.1)
        for down in (True, False):
            self.remote("NotifyPointerButton", GLib.Variant("(ib)", (button, down)))
            time.sleep(0.05)  # as a finger does
        time.sleep(0.4)

    def wheel(self, x: float, y: float, steps: int) -> None:
        for dx, dy in [(-5000, -5000), (x, y)]:
            self.remote("NotifyPointerMotionRelative", GLib.Variant("(dd)", (dx, dy)))
            time.sleep(0.1)
        for _ in range(abs(steps)):
            self.remote("NotifyPointerAxisDiscrete", GLib.Variant("(ui)", (0, 1 if steps > 0 else -1)))
            time.sleep(0.05)

    def double_click(self, x: float, y: float, times: int = 2, drag_to=None) -> None:
        for dx, dy in [(-5000, -5000), (x, y)]:
            self.remote("NotifyPointerMotionRelative", GLib.Variant("(dd)", (dx, dy)))
            time.sleep(0.1)
        for down in ((True, False) * times)[:-1]:
            self.remote("NotifyPointerButton", GLib.Variant("(ib)", (0x110, down)))
        if drag_to:
            for _ in range(10):
                step = ((drag_to[0] - x) / 10, (drag_to[1] - y) / 10)
                self.remote("NotifyPointerMotionRelative", GLib.Variant("(dd)", step))
                time.sleep(0.03)
        self.remote("NotifyPointerButton", GLib.Variant("(ib)", (0x110, False)))
        time.sleep(0.4)

    def drag(self, start: tuple[float, float], end: tuple[float, float], hold: float = 0) -> None:
        """Moves the pointer from a point to another with the button pressed."""
        def move(dx: float, dy: float) -> None:
            self.remote("NotifyPointerMotionRelative", GLib.Variant("(dd)", (dx, dy)))
            time.sleep(0.03)

        move(-5000, -5000)
        move(*start)
        self.remote("NotifyPointerButton", GLib.Variant("(ib)", (0x110, True)))
        for _ in range(10):
            move((end[0] - start[0]) / 10, (end[1] - start[1]) / 10)
        time.sleep(hold)
        self.remote("NotifyPointerButton", GLib.Variant("(ib)", (0x110, False)))
        time.sleep(0.4)

    def start(self, *arguments, wait: float = 3, recover: bool = False) -> subprocess.Popen:
        """Starts the program and wakes the keyboard up: the first key would be lost."""
        if not recover:  # what the previous test left would open a dialog
            shutil.rmtree(Path(self.env["XDG_DATA_HOME"]) / "scrptor", ignore_errors=True)
        program = subprocess.Popen([PROGRAM, *arguments], env=self.env)
        time.sleep(wait)
        # Left on a menu, the pointer would open what is under it and take the letters.
        self.remote("NotifyPointerMotionRelative", GLib.Variant("(dd)", (5000, 5000)))
        self.key("Shift_L")
        time.sleep(0.2)
        return program

    def picture(self, program, name: str) -> None:
        time.sleep(0.4)
        shot = OUT / "window.png"
        shot.unlink(missing_ok=True)
        for attempt in range(150):
            if attempt % 30 == 0:  # there is nothing to draw while a dialog opens
                (OUT / "window.request").touch()
            time.sleep(0.1)
            if shot.exists():
                time.sleep(0.3)
                shot.rename(OUT / name)
                return
        raise SystemExit("no picture")


def basics(session: Session) -> None:
    """Typing, bold, italics, clicking and saving."""
    document = OUT / "document.typ"
    document.write_text(START)
    program = session.start(document, wait=4)
    try:
        session.picture(program, "1-open.png")
        session.key("Control_L", "Home")
        session.key("Down")
        session.key("End")
        session.type(" Café #1 costs 5$, ")
        session.key("Control_L", "b")
        session.type("very")
        session.key("Control_L", "b")
        session.type(" much.")
        session.key("Return")
        session.picture(program, "2-typed.png")
        session.type("Other text")
        session.key("Shift_L", "Control_L", "Left")
        session.key("Control_L", "i")
        session.picture(program, "3-italic.png")
        session.key("Control_L", "s")
        time.sleep(0.5)
        expected = START.replace(
            "First paragraph.",
            "First paragraph. Café \\#1 costs 5\\$, *very* much.\n\nOther _text_",
        )
        assert document.read_text() == expected, "unexpected text"
        session.key("Control_L", "Home")
        session.click(300, 340)
        session.type("X")
        session.picture(program, "4-click.png")
        session.key("Control_L", "s")
        time.sleep(0.5)
        assert "= TrialX" in document.read_text(), "the click missed the title"
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def long_document(session: Session) -> None:
    """Fast typing on about 90 pages: slow layouts must not lose characters."""
    paragraph = "a long path over the mountain at evening " * 18
    start = '#set page(paper: "a4")\n\nStart.\n\n' + f"{paragraph.strip()}.\n\n" * 500
    document = OUT / "long.typ"
    document.write_text(start)
    program = session.start(document, wait=6)
    try:
        session.key("Control_L", "Home")
        session.key("End")
        typed = " This text is typed very fast, without waiting for the page."
        session.type(typed)
        session.key("Control_L", "s")
        time.sleep(1.5)
        assert document.read_text() == start.replace("Start.", "Start." + typed, 1), "lost text"
        session.key("Control_L", "End")
        time.sleep(1)
        session.type(" End")
        session.picture(program, "5-long.png")
        # Unsaved changes: closing must ask, not quit.
        session.key("Control_L", "w")
        time.sleep(0.7)
        assert program.poll() is None, "closed without asking"
        session.picture(program, "6-closing.png")
    finally:
        program.terminate()
        program.wait(5)


def memory(session: Session) -> None:
    """Writing in a long document does not fill the memory, and a pause gives some back."""
    line = "a long path over the mountain at evening " * 12
    parts = ["#set heading(numbering: \"1.1\")\n\n#outline()"]
    for n in range(1, 60):
        parts += [f"= Part {n} <part-{n}>", f"{line}#footnote[A note, number {n}.] and more.", f"See @part-{n}."]
        parts += [line.strip() + "."] * 4 + ["- one\n- two\n- three", "#table(\n  columns: 2,\n  [a], [b],\n)"]
    document = OUT / "memory.typ"
    document.write_text("\n\n".join(parts) + "\n")
    program = session.start(document, wait=8)

    def held() -> int:
        status = Path(f"/proc/{program.pid}/status").read_text()
        return int(re.search(r"VmRSS:\s+(\d+)", status)[1]) // 1024

    try:
        opened = held()
        session.key("Control_L", "Home")
        for _ in range(5):
            session.key("Page_Down")
        session.key("End")
        for _ in range(50):
            session.type("a")
            time.sleep(0.06)
        time.sleep(0.6)
        written = held()
        time.sleep(4)
        rested = held()
        print(f"memory: {opened} MB opened, {written} after 50 keys, {rested} after a pause")
        assert written < opened * 2.5, "the memory fills"
        assert rested < written * 0.9, "nothing is given back"
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def highlight_centre(session: Session, program) -> tuple[float, float]:
    """The middle of the first line of selected text (light blue pixels)."""
    session.picture(program, "9-selection.png")
    image = GdkPixbuf.Pixbuf.new_from_file(str(OUT / "9-selection.png"))
    pixels, stride, step = image.get_pixels(), image.get_rowstride(), image.get_n_channels()
    found = []
    for y in range(130, image.get_height() - 40):
        for x in range(160, 940):
            i = y * stride + x * step
            if pixels[i] < 205 and pixels[i + 2] > 240:
                found.append((x, y))
    assert found, "nothing is highlighted"
    line = [p for p in found if p[1] < found[0][1] + 12]
    return sum(p[0] for p in line) / len(line), sum(p[1] for p in line) / len(line)


def menus_and_selection(session: Session) -> None:
    """Deleting selections inside functions, right button, titles, copy and paste."""
    document = OUT / "columns.typ"
    document.write_text("#columns(2)[\n  First word here.\n\n  Second line.\n]\n")
    program = session.start(document, wait=3)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        session.key("Control_L", "Home")
        session.key("Shift_L", "Control_L", "Right")
        session.key("Delete")
        assert "[\n  word here." in saved() or "[\n   word here." in saved(), saved()
        session.key("Control_L", "z")
        session.key("Control_L", "Home")
        session.key("Shift_L", "Control_L", "Right")
        session.key("BackSpace")
        assert "First" not in saved(), saved()
        session.key("Control_L", "z")
        assert "First word here." in saved(), saved()

        # Title from the keyboard, then back to normal text.
        session.key("Control_L", "Home")
        session.key("Control_L", "Alt_L", "2")
        assert "  == First word here." in saved(), saved()
        session.picture(program, "10-heading.png")
        session.key("Control_L", "Alt_L", "0")
        assert "==" not in saved(), saved()

        # Copy and paste.
        session.key("Shift_L", "End")
        session.key("Control_L", "c")
        session.key("Control_L", "End")
        session.key("Control_L", "v")
        time.sleep(0.4)
        assert saved().count("First word here.") == 2, saved()

        # Right button on the selection: the first entry is "Cut".
        session.key("Control_L", "Home")
        session.key("Shift_L", "End")
        x, y = highlight_centre(session, program)
        session.click(x, y, 0x111)
        session.key("Home")
        session.key("Return")
        time.sleep(0.4)
        text = saved()
        assert text.count("First word here.") == 1, text
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def lists(session: Session) -> None:
    """Making, nesting and leaving lists from the keyboard."""
    document = OUT / "list.typ"
    document.write_text("Shopping")
    program = session.start(document, wait=3)
    try:
        session.key("Control_L", "End")
        session.key("Return")
        session.key("Control_L", "Shift_L", "l")
        session.type("fruit")
        session.key("Return")
        session.key("Tab")
        session.type("apples")
        session.key("Return")
        session.key("Shift_L", "Tab")
        session.type("bread")
        session.picture(program, "11-list.png")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text == "Shopping\n\n- fruit\n  - apples\n- bread", repr(text)
    finally:
        program.terminate()
        program.wait(5)


def settings(session: Session) -> None:
    """The settings window changes the document at once and is undone in one step."""
    document = OUT / "settings.typ"
    original = '#set page(paper: "a4")\n\nText'
    document.write_text(original)
    program = session.start(document)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        session.key("Control_L", "Shift_L", "p")
        time.sleep(1)
        session.picture(program, "12-settings.png")
        # The paper has the focus: open the list and take the first one.
        session.key("space")
        time.sleep(0.5)
        session.key("Down")
        session.key("Return")
        time.sleep(0.5)
        session.key("Tab")
        session.key("space")
        time.sleep(0.5)
        session.picture(program, "13-settings-changed.png")
        session.key("Escape")
        time.sleep(0.5)
        text = saved()
        assert text == '#set page(paper: "a3", flipped: true)\n\nText', repr(text)
        session.key("Control_L", "z")
        text = saved()
        assert text == original, repr(text)

        # A margin typed without Enter: it is the fourth row.
        session.key("Control_L", "Shift_L", "p")
        time.sleep(1)
        for _ in range(3):
            session.key("Tab")
        session.key("Control_L", "a")
        session.type("4")
        session.picture(program, "13-margin.png")
        session.key("Escape")
        time.sleep(0.5)
        text = saved()
        assert "top: 4cm" in text, repr(text)

        # The header, in the last page of the window.
        session.key("Control_L", "Shift_L", "p")
        time.sleep(1)
        session.click(735, 233)
        time.sleep(0.6)
        for _ in range(2):
            session.key("Tab")
        session.type("My header")
        time.sleep(0.5)
        session.picture(program, "13-header.png")
        session.key("Escape")
        time.sleep(0.5)
        text = saved()
        assert "header: [My header]" in text, repr(text)
    finally:
        program.terminate()
        program.wait(5)


def export(session: Session) -> None:
    """The PDF is written next to the document."""
    document = OUT / "export.typ"
    document.write_text("One\n\n#pagebreak()\n\nTwo")
    pdf = document.with_suffix(".pdf")
    pdf.unlink(missing_ok=True)
    program = session.start(document)
    try:
        session.key("Control_L", "Shift_L", "e")
        time.sleep(1.5)
        session.key("Return")
        for _ in range(50):
            time.sleep(0.1)
            if pdf.exists() and pdf.stat().st_size:
                break
        info = subprocess.run(["pdfinfo", pdf], capture_output=True, text=True, check=True)
        assert re.search(r"Pages: +2\b", info.stdout), info.stdout
        session.picture(program, "15-exported.png")
        session.key("Control_L", "p")
        time.sleep(1.5)
        # The print window is open if it gets the keys in place of the page.
        session.type("zz")
        session.key("Escape")
        time.sleep(0.5)
        session.type("K")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text == "KOne\n\n#pagebreak()\n\nTwo", repr(text)
    finally:
        program.terminate()
        program.wait(5)


def find(session: Session) -> None:
    """Find and replace, all from the keyboard."""
    document = OUT / "find.typ"
    document.write_text("One *two*\n\ntwo three")
    program = session.start(document)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        session.key("Control_L", "h")
        time.sleep(0.5)
        session.type("two")
        time.sleep(0.5)
        session.picture(program, "14-find.png")
        # Next match, then to the replacement.
        session.key("Return")
        session.key("Tab")
        session.type("2")
        session.key("Return")
        session.key("Escape")
        text = saved()
        assert text == "One *two*\n\n2 three", repr(text)
        session.key("Control_L", "z")
        text = saved()
        assert text == "One *two*\n\ntwo three", repr(text)
    finally:
        program.terminate()
        program.wait(5)


def recovery(session: Session) -> None:
    """What was not saved survives the death of the program."""
    document = OUT / "recovery.typ"
    document.write_text("saved")
    program = session.start(document)
    session.type("not ")
    time.sleep(6)
    program.kill()
    program.wait(5)
    assert document.read_text() == "saved"

    program = session.start(recover=True)
    try:
        session.picture(program, "16-recovery.png")
        session.key("Return")
        time.sleep(3)
        session.key("Shift_L")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text == "not saved", repr(text)
        left = list(Path(session.env["XDG_DATA_HOME"]).rglob("*.typ"))
        assert not left, f"copies left behind: {left}"
    finally:
        program.terminate()
        program.wait(5)


def copy_on_leaving(session: Session) -> None:
    """Leaving the window makes the safety copy, without waiting for the next one."""
    document, other = OUT / "leaving.typ", OUT / "elsewhere.typ"
    document.write_text("saved")
    other.write_text("other")
    program = session.start(document)
    folder = Path(session.env["XDG_DATA_HOME"]) / "scrptor" / "recovery"

    def copied() -> str:
        return "".join(copy.read_text() for copy in folder.glob("*.typ"))

    try:
        session.type("a")
        for _ in range(80):
            if copied():
                break
            time.sleep(0.1)
        # Just after a copy: the next one is five seconds away.
        session.type("b")
        assert "ab" not in copied(), "copied too early for this test"
        second = subprocess.Popen([PROGRAM, other], env=session.env)
        time.sleep(3)
        text = copied()
        second.terminate()
        second.wait(5)
        assert text == "absaved", repr(text)
    finally:
        program.terminate()
        program.wait(5)


def no_safety_copy(session: Session) -> None:
    """If the safety copy cannot be written, the bar at the bottom says so."""
    document = OUT / "no-copy.typ"
    document.write_text("saved")
    program = session.start(document)
    folder = Path(session.env["XDG_DATA_HOME"]) / "scrptor" / "recovery"

    def bar(name: str) -> bytes:
        session.picture(program, name)
        picture = GdkPixbuf.Pixbuf.new_from_file(str(OUT / name))
        height = picture.get_height()
        # Row by row: what pads the rows is not the same every time.
        part = picture.new_subpixbuf(0, height - 28, 500, 28).copy()
        size = part.get_n_channels() * 500
        rows = (part.get_rowstride() * row for row in range(28))
        return b"".join(part.get_pixels()[at : at + size] for at in rows)

    try:
        empty = bar("97-copy-before.png")
        folder.chmod(0o500)
        session.type("not ")
        time.sleep(6)
        assert bar("97-no-copy.png") != empty, "nothing is said"
    finally:
        folder.chmod(0o700)
        program.terminate()
        program.wait(5)


def mouse_and_accents(session: Session) -> None:
    """Selecting by dragging and typing with dead keys."""
    document = OUT / "mouse.typ"
    document.write_text("First line\n\nSecond line")
    program = session.start(document)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        session.key("Control_L", "a")
        x, y = highlight_centre(session, program)
        session.key("Control_L", "Home")
        # From above the first line to its right: everything on the first line.
        session.drag((x - 60, y - 13), (x + 200, y - 13))
        session.picture(program, "17-drag.png")
        session.key("Delete")
        text = saved()
        assert "Second line" in text and len(text) < 20, repr(text)
        session.key("Control_L", "z")
        session.key("Control_L", "End")
        session.key("dead_acute")
        session.key("e")
        session.key("dead_grave")
        session.key("a")
        text = saved()
        assert text.endswith("Second lineéà"), repr(text)
        # Three clicks take the paragraph, and one Undo brings it back.
        session.double_click(x - 15, y - 13, times=3)
        session.type("New")
        text = saved()
        assert text.startswith("New\n\nSecond"), repr(text)
        session.key("Control_L", "z")
        text = saved()
        assert text.startswith("First line\n\nSecond"), repr(text)
        session.key("Control_L", "End")
        session.key("Control_L", "BackSpace")
        text = saved()
        assert text == "First line\n\nSecond ", repr(text)
    finally:
        program.terminate()
        program.wait(5)


def files(session: Session) -> None:
    """Save As, Open and the warning when the file has changed on disk."""
    for name in ("first.typ", "second.typ"):
        (OUT / name).unlink(missing_ok=True)
    first, second = OUT / "first.typ", OUT / "second.typ"
    first.write_text("one")
    program = session.start(first)
    try:
        session.type("A ")
        session.key("Control_L", "Shift_L", "s")
        time.sleep(1.5)
        session.key("Control_L", "a")
        session.type(str(second))
        session.key("Return")
        time.sleep(1.5)
        assert second.read_text() == "A one", repr(second.read_text())
        assert first.read_text() == "one", "Save As changed the old file"

        # Another program changes it: Cancel leaves it alone, Overwrite does not.
        second.write_text("changed elsewhere")
        session.type("B ")
        session.key("Control_L", "s")
        time.sleep(1)
        session.picture(program, "18-changed.png")
        session.key("Escape")
        time.sleep(0.5)
        assert second.read_text() == "changed elsewhere"
        session.key("Control_L", "s")
        time.sleep(1)
        session.key("Tab")
        session.key("Return")
        time.sleep(1)
        assert second.read_text() == "A B one", repr(second.read_text())

        session.key("Control_L", "o")
        time.sleep(1.5)
        session.type(str(first))
        time.sleep(0.5)
        session.key("Return")
        time.sleep(2)
        session.type("C ")
        session.key("Control_L", "s")
        time.sleep(1)
        session.picture(program, "19-opened.png")
        assert first.read_text() == "C one", repr(first.read_text())
    finally:
        program.terminate()
        program.wait(5)


def changed_outside(session: Session) -> None:
    """Coming back to the window, it says that another program changed the file."""
    document, other = OUT / "outside.typ", OUT / "elsewhere.typ"
    document.write_text("one two")
    other.write_text("other")
    program = session.start(document)

    def go_and_come_back() -> None:
        second = session.start(other)
        second.terminate()
        second.wait(5)
        time.sleep(1)

    try:
        session.type("A ")
        session.key("Control_L", "s")
        time.sleep(0.5)
        document.write_text("changed elsewhere")
        go_and_come_back()
        session.picture(program, "99-changed.png")
        # Nothing is loaded by itself.
        assert document.read_text() == "changed elsewhere"
        session.click(1036, 106)
        time.sleep(1)
        session.picture(program, "99-loaded.png")
        session.type("B")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text == "chBanged elsewhere", repr(text)

        # Deleted: what is in the window is not saved any more.
        document.unlink()
        go_and_come_back()
        session.picture(program, "99-gone.png")
        session.key("Control_L", "w")
        time.sleep(1)
        assert program.poll() is None, "the only copy was lost without asking"
        session.key("Return")
        time.sleep(1.5)
        assert document.read_text() == "chBanged elsewhere"
        assert program.poll() is not None, "still open"
    finally:
        program.terminate()
        program.wait(5)


def same_file_twice(session: Session) -> None:
    """A file already open comes forward: two windows would overwrite each other."""
    document, link = OUT / "same.typ", OUT / "same-link.typ"
    document.write_text("one")
    link.unlink(missing_ok=True)
    link.symlink_to(document)
    program = session.start(document, link)
    try:
        session.type("A ")
        session.key("Control_L", "s")
        time.sleep(0.6)
        assert document.read_text() == "A one"
        assert link.is_symlink()
        session.key("Control_L", "w")
        time.sleep(1.5)
        assert program.poll() is not None, "there was another window"

        # After a crash, what is recovered goes in the window just opened on the file.
        program = session.start(document)
        session.type("B ")
        time.sleep(6)
        program.kill()
        program.wait(5)
        program = session.start(document, recover=True)
        session.key("Return")
        time.sleep(2)
        session.picture(program, "100-recovered.png")
        session.key("Control_L", "s")
        time.sleep(0.6)
        assert "B " in document.read_text(), document.read_text()
        session.key("Control_L", "w")
        time.sleep(1.5)
        assert program.poll() is not None, "there was another window"
    finally:
        program.terminate()
        program.wait(5)


def italian(session: Session) -> None:
    """The labels follow the language of the system."""
    session.env |= {"LANGUAGE": "it", "LC_ALL": "it_IT.UTF-8"}
    program = session.start()
    try:
        session.key("Control_L", "Shift_L", "p")
        session.picture(program, "20-italian.png")
        assert program.poll() is None
    finally:
        program.terminate()
        program.wait(5)
        del session.env["LANGUAGE"]
        session.env["LC_ALL"] = "C.UTF-8"


def code_panel(session: Session) -> None:
    """Code is edited in the panel, which reports errors and follows the page."""
    document = OUT / "code.typ"
    document.write_text("Area: $a b$ end")
    program = session.start(document)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        # Six steps right: before the formula. Ctrl+E would take the whole document,
        # so the formula is clicked twice.
        session.double_click(292, 210)
        time.sleep(0.5)
        session.key("Control_L", "a")
        session.type("$a c$")
        time.sleep(1)
        session.picture(program, "21-code.png")
        text = saved()
        assert text == "Area: $a c$ end", repr(text)
        session.key("BackSpace")
        time.sleep(0.6)
        session.picture(program, "22-code-error.png")
        text = saved()
        assert text == "Area: $a c$ end", "half written code was accepted"
        session.type("$")
        session.key("Escape")
        session.key("Control_L", "Home")
        session.type("X")
        text = saved()
        assert text == "XArea: $a c$ end", repr(text)
    finally:
        program.terminate()
        program.wait(5)


def refused_code(session: Session) -> None:
    """Code with an error is not said to be saved, and is not lost without asking."""
    document = OUT / "refused.typ"
    document.write_text("Area: $a b$ end")
    program = session.start(document)
    try:
        session.double_click(292, 210)
        time.sleep(0.5)
        session.key("Control_L", "a")
        session.type("$a c")
        session.key("Control_L", "s")
        time.sleep(0.6)
        session.picture(program, "98-refused-saved.png")
        assert document.read_text() == "Area: $a b$ end", "half written code was saved"
        # At once: also what was written just before is asked about.
        session.type(" d")
        session.key("Control_L", "w")
        time.sleep(1)
        assert program.poll() is None, "the code was lost without asking"
        session.picture(program, "98-refused-closing.png")
        session.key("Escape")
        time.sleep(0.5)
        # A movement on the page does not throw it away.
        session.click(300, 600)
        session.click(980, 600)
        session.key("Control_L", "End")
        # Finished and closed before the pause: the document has it, and asks to save.
        session.type("$")
        session.key("Control_L", "w")
        time.sleep(1)
        assert program.poll() is None, "the last change was lost without asking"
        session.key("Return")
        time.sleep(1.5)
        assert document.read_text() == "Area: $a c d$ end", document.read_text()
        assert program.poll() is not None, "still open"
    finally:
        program.terminate()
        program.wait(5)


def code_follows(session: Session) -> None:
    """The panel shows the code of the paragraph with the caret, also far away."""
    document = OUT / "follows.typ"
    lines = "".join(f"== Part {i}\n\nSome *bold* words, $x^2$ and `code`.\n\n" for i in range(60))
    document.write_text("#set page(paper: \"a4\") // the paper\n\n" + lines + "The end.\n")
    program = session.start(document)
    try:
        session.key("Control_L", "Shift_L", "k")
        time.sleep(1)
        session.click(300, 212)
        time.sleep(0.6)
        session.key("Down")
        time.sleep(0.6)
        session.picture(program, "70-code-start.png")
        session.key("Control_L", "End")
        time.sleep(1)
        session.type(" Word")
        time.sleep(1)
        session.picture(program, "71-code-end.png")
        session.key("Control_L", "s")
        time.sleep(0.6)
        assert document.read_text().endswith("The end. Word\n"), "the keyboard was lost"
    finally:
        program.terminate()
        program.wait(5)


def covers(session: Session) -> None:
    """A page break before the title, a cover with its positions, text in columns."""
    document = OUT / "cover.typ"
    words = "Many words for the columns, one after the other. " * 8
    document.write_text(f"#set heading(numbering: \"1.\")\n\n= Start\n\n{words}\n\nAfter.\n")
    program = session.start(document)
    try:
        session.key("Control_L", "Home")
        session.key("Control_L", "Return")
        time.sleep(0.6)
        session.key("Control_L", "Home")
        session.type("Cover")
        session.key("Return")
        session.type("Author")
        for keys in ("ab", "am"):
            session.hold("Alt_L", "o")
            time.sleep(0.4)
            for key in keys:
                session.key(key)
                time.sleep(0.4)
            session.key("Up")
            time.sleep(0.3)
        session.picture(program, "72-cover.png")
        session.key("Control_L", "End")
        session.key("Up")
        session.hold("Alt_L", "o")
        time.sleep(0.4)
        session.key("n")
        time.sleep(0.4)
        session.picture(program, "73-columns-menu.png")
        session.key("t")
        time.sleep(0.8)
        session.picture(program, "73-columns.png")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        for part in ("#align(horizon)[Cover]", "#align(bottom)[Author]", "#pagebreak()\n\n= Start", "#columns(2)[Many"):
            assert part in text, repr(text)
    finally:
        program.terminate()
        program.wait(5)


def across(session: Session) -> None:
    """The title of an article over its two columns, then its text."""
    document = OUT / "across.typ"
    words = "Many words for the columns, one after the other. " * 40
    document.write_text(f"#set page(columns: 2)\n\nAn article\n\n{words}\n")
    program = session.start(document)
    try:
        session.key("Control_L", "Home")
        session.hold("Alt_L", "o")
        time.sleep(0.4)
        for key in "na":
            session.key(key)
            time.sleep(0.5)
        time.sleep(0.6)
        session.key("End")
        session.key("Return")
        session.type("Second line")
        time.sleep(0.6)
        session.picture(program, "77-across.png")
        session.key("Return")
        session.key("Return")
        session.type("Below")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        start = '#place(top, scope: "parent", float: true)[An article\n\nSecond line]\n\nBelow'
        assert start in text, repr(text[:200])
    finally:
        program.terminate()
        program.wait(5)


def menu_on_a_selection(session: Session) -> None:
    """The right button keeps the selection, also between its lines and in the margin."""
    document = OUT / "right-button.typ"
    words = "Many words for the lines, one after the other. " * 5
    document.write_text(f"{words}\n\n{words}\n")
    program = session.start(document)
    try:
        # On a line, between two, between two paragraphs, in the margin.
        for x, y in [(400, 215), (400, 220), (400, 279), (220, 230)]:
            session.key("Control_L", "a")
            session.click(x, y, 0x111)
            session.key("t")
            time.sleep(0.4)
            session.key("Control_L", "s")
            time.sleep(0.5)
            assert not document.read_text().strip(), (x, y, document.read_text()[:60])
            session.key("Control_L", "z")
            time.sleep(0.3)
        # One line alone, from just under it.
        session.double_click(400, 210, times=2)
        session.click(395, 219, 0x111)
        session.key("t")
        time.sleep(0.4)
        session.key("Control_L", "s")
        time.sleep(0.5)
        assert len(document.read_text()) < 2 * len(words), "nothing was cut"
        session.key("Control_L", "z")
        time.sleep(0.3)
        # With the menu open, another right click opens it at the new place.
        session.key("Control_L", "Home")
        session.click(300, 215, 0x111)
        session.click(900, 315, 0x111)
        session.key("Escape")
        session.type("X")
        session.key("Control_L", "s")
        time.sleep(0.5)
        assert document.read_text().rstrip().endswith("other.X"), document.read_text()[-60:]
    finally:
        program.terminate()
        program.wait(5)


def squares(session: Session) -> None:
    """A table made from the squares under its button."""
    document = OUT / "squares.typ"
    document.write_text("")
    program = session.start(document)
    try:
        session.click(895, 63)
        time.sleep(0.8)
        session.key("Down")
        session.key("Left")
        time.sleep(0.4)
        session.picture(program, "76-squares.png")
        session.key("Return")
        time.sleep(0.8)
        session.type("word")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text.count("[") == 8 and "[word]" in text and "columns: (1fr, 1fr)" in text, repr(text)
    finally:
        program.terminate()
        program.wait(5)


def bottom_bar(session: Session) -> None:
    """The menu of the zoom, and a refusal that is seen."""
    document = OUT / "bottom.typ"
    document.write_text("Some words here.\n")
    program = session.start(document)
    try:
        session.key("Control_L", "End")
        session.click(1027, 985)
        time.sleep(0.6)
        session.picture(program, "77-zoom-menu.png")
        session.key("Return")
        time.sleep(0.8)
        # The break of a column where there are none.
        session.hold("Alt_L", "i")
        time.sleep(0.4)
        session.key("u")
        time.sleep(0.6)
        session.picture(program, "78-refused.png")
        session.type("!")
        session.key("Control_L", "s")
        time.sleep(0.6)
        assert document.read_text() == "Some words here.!\n", "the keyboard was lost"
    finally:
        program.terminate()
        program.wait(5)


def above_the_contents(session: Session) -> None:
    """Ctrl+Home goes above a table of contents; all deleted, one page is left."""
    document = OUT / "above.typ"
    rules = '#set page(paper: "a4")\n#set text(lang: "it")\n\n'
    document.write_text(rules + "#outline()\n\n= Start\n")
    program = session.start(document)
    try:
        session.key("Control_L", "End")
        session.key("Control_L", "Home")
        time.sleep(0.5)
        session.picture(program, "79-above.png")
        session.type("Cover")
        session.key("Control_L", "s")
        time.sleep(0.5)
        assert document.read_text() == rules + "Cover\n\n#outline()\n\n= Start\n", repr(document.read_text())
        session.key("Control_L", "Return")
        time.sleep(0.5)
        session.key("Control_L", "a")
        session.key("Delete")
        time.sleep(1)
        session.picture(program, "80-emptied.png")
        session.key("Control_L", "s")
        time.sleep(0.5)
        assert document.read_text().strip() == rules.strip(), repr(document.read_text())
        # Enter in front of the title of the contents: a line, not a page.
        session.key("Control_L", "z")
        session.key("Control_L", "z")
        session.click(275, 247)
        session.key("Left")
        session.key("Left")
        session.key("Return")
        time.sleep(0.8)
        session.picture(program, "81-line-above.png")
        session.key("Control_L", "s")
        time.sleep(0.5)
        assert document.read_text().startswith(rules), repr(document.read_text())
    finally:
        program.terminate()
        program.wait(5)


def a_whole_document(session: Session) -> None:
    """What Getting started says, from the first word to the PDF, with keys and mouse only."""
    document = OUT / "whole.typ"
    document.write_text("")
    program = session.start(document)

    def step(name: str) -> None:
        time.sleep(0.8)
        session.picture(program, f"90-{name}.png")

    try:
        session.type("Introduction")
        session.key("Control_L", "Alt_L", "1")
        session.key("Return")
        session.type("The path starts behind the old mill. ")
        session.key("Control_L", "b")
        session.type("Two hours")
        session.key("Control_L", "b")
        session.type(" to the pass.")
        session.key("Control_L", "Alt_L", "f")
        time.sleep(0.4)
        session.type("In summer.")
        session.key("Escape")
        session.key("Return")
        session.key("Control_L", "Shift_L", "l")
        session.type("water")
        session.key("Return")
        session.type("a map")
        session.key("Return")
        session.key("Return")
        step("1-text")
        session.type("What to know")
        session.key("Control_L", "Alt_L", "2")
        session.key("Return")
        session.click(895, 63)
        time.sleep(0.8)
        session.key("Return")
        time.sleep(0.6)
        for word in ["Stretch", "Climb", "Time", "Mill", "350 m", "50 min", "Spring", "420 m", "70 min"]:
            session.type(word)
            if word != "70 min":
                session.key("Tab")
        step("2-table")
        session.key("Control_L", "End")
        session.type("After the table, a formula ")
        session.key("Control_L", "Alt_L", "m")
        time.sleep(0.5)
        session.type("t = d / 4")
        session.key("Escape")
        time.sleep(0.4)
        session.type(" and the end.")
        step("3-formula")
        session.key("Control_L", "Home")
        session.key("Return")
        session.key("Control_L", "Home")
        # Insert > Contents and Lists > Table of Contents.
        session.hold("Alt_L", "i")
        time.sleep(0.5)
        step("4-menu")
        session.key("s")
        time.sleep(0.5)
        session.key("t")
        step("5-contents")
        session.key("Control_L", "Home")
        session.type("The Mountain Path")
        session.key("Shift_L", "Home")
        session.click(325, 63)
        session.key("Control_L", "a")
        session.type("28")
        session.key("Return")
        session.key("Control_L", "e")
        time.sleep(0.4)
        # The button of the place on the page, then its second entry.
        session.click(703, 63)
        time.sleep(0.5)
        session.key("Down")
        session.key("Return")
        time.sleep(0.5)
        session.key("End")
        session.key("Control_L", "Return")
        step("6-cover")
        session.key("Control_L", "End")
        session.key("Control_L", "s")
        time.sleep(0.5)
        expected = """#show figure.where(kind: table): set block(breakable: true)

#align(center + horizon)[#text(size: 28pt)[The Mountain Path]]

#pagebreak()

#outline()

= Introduction

The path starts behind the old mill. *Two hours* to the pass.#footnote[In summer.]

- water
- a map

== What to know

#figure(table(
  columns: (1fr, 1fr, 1fr),
  [Stretch], [Climb], [Time],
  [Mill], [350 m], [50 min],
  [Spring], [420 m], [70 min],
))

After the table, a formula $t = d / 4$ and the end."""
        assert document.read_text().strip() == expected, document.read_text()
    finally:
        program.terminate()
        program.wait(5)


def help_menu(session: Session) -> None:
    """The shortcuts and the version: they open, close, and the keys go back to the page."""
    document = OUT / "help.typ"
    document.write_text("Text")
    program = session.start(document)
    try:
        for entry, name in [("k", "shortcuts"), ("a", "about")]:
            session.hold("Alt_L", "h")
            time.sleep(0.5)
            session.key(entry)
            time.sleep(1)
            session.picture(program, f"95-{name}.png")
            session.key("Escape")
            time.sleep(0.8)
        session.key("Control_L", "End")
        session.type("!")
        session.key("Control_L", "s")
        time.sleep(0.6)
        assert document.read_text().strip() == "Text!", repr(document.read_text())
    finally:
        program.terminate()
        program.wait(5)


def recent_files(session: Session) -> None:
    """A file opened before is in the menu, and opens in place of a document that is saved."""
    first, second = OUT / "recent-one.typ", OUT / "recent_two.typ"
    first.write_text("First")
    second.write_text("Second")
    program = session.start(first)
    time.sleep(1)
    program.terminate()
    program.wait(5)
    # What the first one left is still there.
    program = session.start(second, recover=True)
    try:
        session.hold("Alt_L", "f")
        time.sleep(0.5)
        session.key("r")
        time.sleep(0.8)
        session.picture(program, "96-recent.png")
        # The file that is open is not there.
        session.key("Return")
        time.sleep(1)
        session.key("Control_L", "End")
        session.type("!")
        session.key("Control_L", "s")
        time.sleep(0.6)
        session.picture(program, "96-recent-opened.png")
        assert first.read_text().strip() == "First!", repr(first.read_text())
        assert second.read_text() == "Second", repr(second.read_text())
    finally:
        program.terminate()
        program.wait(5)


def narrow_window(session: Session) -> None:
    """The size of the last time, and the buttons that do not fit on a second row."""
    document = OUT / "narrow.typ"
    document.write_text("Text")
    folder = Path(session.env["XDG_DATA_HOME"]) / "scrptor"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "window.txt").write_text("800 700\n")
    program = session.start(document, recover=True)
    try:
        session.picture(program, "97-narrow.png")
        width = GdkPixbuf.Pixbuf.new_from_file(str(OUT / "97-narrow.png")).get_width()
        assert width == 800, width
        session.key("Control_L", "End")
        session.key("Control_L", "e")
        session.type("!")
        session.key("Control_L", "s")
        time.sleep(0.6)
        assert document.read_text().strip() == "#align(center)[Text!]", repr(document.read_text())
    finally:
        program.terminate()
        program.wait(5)


def narrow_menus(session: Session) -> None:
    """The menus of a window that is too narrow for their bar are in one button."""
    document = OUT / "narrow-menus.typ"
    document.write_text("Text")
    folder = Path(session.env["XDG_DATA_HOME"]) / "scrptor"
    session.env |= {"LANGUAGE": "it", "LC_ALL": "it_IT.UTF-8"}
    try:
        for width in (620, 400):
            shutil.rmtree(folder, ignore_errors=True)
            folder.mkdir(parents=True)
            (folder / "window.txt").write_text(f"{width} 700\n")
            document.write_text("Text")
            program = session.start(document, recover=True)
            try:
                session.key("Control_L", "End")
                session.key("Control_L", "a")
                session.picture(program, f"97-menus-{width}.png")
                shown = GdkPixbuf.Pixbuf.new_from_file(str(OUT / f"97-menus-{width}.png"))
                assert shown.get_width() == width, shown.get_width()
                # Format, then the entry with the letter of bold.
                session.hold("Alt_L", "o")
                time.sleep(0.5)
                session.picture(program, f"97-menus-{width}-one.png")
                session.key("e")
                time.sleep(0.5)
                session.type("Z")
                session.key("Control_L", "s")
                time.sleep(0.6)
                assert document.read_text().strip() == "*Z*", repr(document.read_text())
                # F10 opens them all, and Esc goes back to the page.
                session.key("F10")
                time.sleep(0.5)
                session.picture(program, f"97-menus-{width}-all.png")
                session.key("Escape")
                time.sleep(0.4)
                session.type("Y")
                session.key("Control_L", "s")
                time.sleep(0.6)
                assert document.read_text().strip() == "*ZY*", repr(document.read_text())
                # To be looked at: the buttons that were out of the window.
                session.key("Control_L", "h")
                time.sleep(0.8)
                session.picture(program, f"97-find-{width}.png")
                session.key("Escape")
                time.sleep(0.4)
                session.key("Control_L", "Shift_L", "t")
                time.sleep(1.5)
                session.picture(program, f"97-templates-{width}.png")
                session.key("Escape")
            finally:
                program.terminate()
                program.wait(5)
    finally:
        del session.env["LANGUAGE"]
        session.env["LC_ALL"] = "C.UTF-8"


def dark_theme(session: Session) -> None:
    """The window in the dark, with its panels and the settings: to be looked at."""
    document = OUT / "dark.typ"
    document.write_text(
        '#set heading(numbering: "1.")\n\n= Night\n\nSome *bold* words, $x^2$ and #link("https://x.org")[a site].\n\n'
        "== Stars\n\n- one\n- two\n\n#figure(table(\n  columns: (1fr, 1fr),\n  [a], [b],\n), caption: [Table])\n"
    )
    session.env["ADW_DEBUG_COLOR_SCHEME"] = "prefer-dark"
    try:
        program = session.start(document)
    finally:
        del session.env["ADW_DEBUG_COLOR_SCHEME"]
    try:
        session.key("F9")
        session.key("Control_L", "Shift_L", "k")
        time.sleep(1)
        session.picture(program, "74-dark.png")
        session.key("Control_L", "Shift_L", "p")
        time.sleep(1)
        session.picture(program, "75-dark-settings.png")
    finally:
        program.terminate()
        program.wait(5)


def fields(session: Session) -> None:
    """Clipboard and undo commands act on the field that has the keyboard."""
    document = OUT / "fields.typ"
    document.write_text("page")
    program = session.start(document)
    try:
        session.key("Control_L", "f")
        time.sleep(0.4)
        session.type("abc")
        session.key("Control_L", "a")
        session.key("Control_L", "x")
        time.sleep(0.2)
        session.key("Control_L", "v")
        session.key("Control_L", "v")
        time.sleep(0.3)
        session.picture(program, "23-fields.png")
        session.key("Control_L", "s")
        time.sleep(0.6)
        assert document.read_text() == "page", repr(document.read_text())
    finally:
        program.terminate()
        program.wait(5)


def links(session: Session) -> None:
    """A new link with its text, then a change of address."""
    document = OUT / "links.typ"
    document.write_text("See")
    program = session.start(document)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        session.key("Control_L", "End")
        session.type(" ")
        session.key("Control_L", "k")
        time.sleep(1)
        session.type("here")
        session.key("Tab")
        session.type("example.org")
        session.picture(program, "24-link.png")
        session.key("Return")
        time.sleep(0.8)
        session.type("!")
        text = saved()
        assert text == 'See #link("https://example.org")[here]!', repr(text)
        session.key("Left")
        session.key("Left")
        session.key("Control_L", "k")
        time.sleep(1)
        session.key("Control_L", "a")
        session.type("me@example.org")
        session.key("Return")
        time.sleep(0.8)
        text = saved()
        assert text == 'See #link("mailto:me@example.org")[here]!', repr(text)
        # A selected word is already the text of the link: only the address is missing.
        session.key("Control_L", "Home")
        session.key("Control_L", "Shift_L", "Right")
        session.key("Control_L", "k")
        time.sleep(1)
        session.picture(program, "24-link-selected.png")
        session.type("example.org")
        session.key("Return")
        time.sleep(0.8)
        text = saved()
        assert text.startswith('#link("https://example.org")[See] #link('), repr(text)
    finally:
        program.terminate()
        program.wait(5)


def notes_and_blocks(session: Session) -> None:
    """Footnotes, page breaks, table of contents and quotes from the keyboard."""
    document = OUT / "notes.typ"
    document.write_text("Text")
    program = session.start(document)
    try:
        session.key("Control_L", "End")
        session.key("Control_L", "Alt_L", "f")
        session.type("Note.")
        session.picture(program, "25-note.png")
        session.key("Escape")
        session.type(" on")
        session.key("Control_L", "Return")
        session.type("New")
        session.key("Control_L", "Shift_L", "q")
        session.key("Return")
        session.key("Return")
        session.type("after")
        session.picture(program, "26-blocks.png")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text == (
            "Text#footnote[Note.] on\n\n#pagebreak()\n\n"
            "#quote(block: true)[New]\n\nafter"
        ), repr(text)
    finally:
        program.terminate()
        program.wait(5)


def images(session: Session) -> None:
    """An image from a file, then a new width with a double click."""
    folder = OUT / "images-test"
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir()
    picture = OUT / "picture.svg"
    picture.write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
        '<rect width="200" height="100" fill="#c33"/></svg>'
    )
    document = folder / "image.typ"
    document.write_text("Text")
    program = session.start(document)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        session.key("Control_L", "End")
        session.key("Control_L", "Alt_L", "i")
        time.sleep(1.5)
        session.type(str(picture))
        time.sleep(0.5)
        session.key("Return")
        time.sleep(3)
        session.type("A box")
        session.key("Return")
        time.sleep(1)
        session.picture(program, "27-image.png")
        text = saved()
        expected = '#figure(image("images/picture.svg", width: 80%), caption: [A box])'
        assert text == f"Text\n\n{expected}\n\n", repr(text)
        assert (folder / "images/picture.svg").exists()
        session.double_click(550, 324)
        time.sleep(1)
        session.picture(program, "28-image-width.png")
        session.key("Control_L", "a")
        session.type("40")
        session.click(628, 566)
        time.sleep(1)
        text = saved()
        assert "width: 40%" in text, repr(text)
        # Half as large again, by a corner.
        session.click(550, 290)
        session.picture(program, "59-corners.png")
        session.drag((671, 354), (792, 400))
        session.picture(program, "60-stretched.png")
        text = saved()
        assert "width: 60%" in text, repr(text)
    finally:
        program.terminate()
        program.wait(5)


def tables(session: Session) -> None:
    """A table filled with Tab, then with one more row and one column less."""
    document = OUT / "table.typ"
    document.write_text("Text")
    program = session.start(document)
    try:
        session.key("Control_L", "End")
        session.key("Control_L", "Alt_L", "t")
        time.sleep(1.5)
        session.key("Return")
        time.sleep(1)
        for i, word in enumerate(["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]):
            if i:
                session.key("Tab")
            session.type(word)
        session.picture(program, "29-table.png")
        session.hold("Shift_L", "F10")
        time.sleep(0.5)
        session.picture(program, "30-table-menu.png")
        session.key("Escape")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text == (
            "#show figure.where(kind: table): set block(breakable: true)\n\n"
            "Text\n\n#figure(table(\n  columns: (1fr, 1fr, 1fr),\n  [a], [b], [c],\n  [d], [e], [f],\n"
            "  [g], [h], [i],\n  [j], [], [],\n))\n\n"
        ), repr(text)
        # The caption from the right button menu, written on the page.
        session.hold("Shift_L", "F10")
        time.sleep(0.6)
        session.key("g")
        time.sleep(0.8)
        session.key("a")
        time.sleep(0.8)
        session.type("Cap")
        session.picture(program, "31-caption.png")
        session.key("Return")
        session.type("under")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text.rstrip().endswith("  [j], [], [],\n), caption: [Cap])\n\nunder"), repr(text)
    finally:
        program.terminate()
        program.wait(5)


def columns_of_a_table(session: Session) -> None:
    """The width of a column from its window, and two cells made one."""
    document = OUT / "columns.typ"
    document.write_text("#table(columns: (1fr, 1fr), [a], [b], [c], [d])")
    program = session.start(document)

    def command(letter: str) -> None:
        session.hold("Alt_L", "t")
        time.sleep(0.5)
        session.key(letter)
        time.sleep(0.8)

    try:
        session.key("Control_L", "Home")
        session.key("Right")
        command("w")
        session.picture(program, "51-column-width.png")
        # From a share of the space to a fixed width. The button is ready: the kind is next.
        session.key("Tab")
        session.key("space")
        time.sleep(0.4)
        session.key("Down")
        session.key("Down")
        session.key("Return")
        time.sleep(0.4)
        session.key("Tab")
        session.key("Control_L", "a")
        session.type("4")
        session.picture(program, "51b-column-width.png")
        session.key("Return")
        time.sleep(0.8)
        session.key("Shift_L", "Right")
        session.key("Shift_L", "Right")
        command("m")
        session.picture(program, "52-merged.png")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text == (
            "#table(columns: (4cm, 1fr), table.cell(colspan: 2)[a\n\nb], [c], [d])"
        ), repr(text)
        # The second row is copied to a third one, which is added.
        session.key("Tab")
        session.key("Shift_L", "Right")
        time.sleep(0.4)
        session.picture(program, "53-cells.png")
        session.key("Control_L", "c")
        session.key("Right")
        session.key("Tab")
        session.key("Control_L", "v")
        time.sleep(0.8)
        session.picture(program, "54-cells-pasted.png")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text.count("[c]") == 2 and text.count("[d]") == 2, repr(text)
    finally:
        program.terminate()
        program.wait(5)


def columns_by_mouse(session: Session) -> None:
    """The border between two columns dragged, then a double click on it."""
    document = OUT / "borders.typ"
    document.write_text("#table(columns: (1fr, 1fr), [aaaa], [b], [c], [d])")
    program = session.start(document)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        session.picture(program, "63-borders.png")
        session.drag((550, 217), (650, 217))
        time.sleep(0.5)
        session.picture(program, "64-border-carried.png")
        text = saved()
        assert "fr, 0." in text and "(1fr" not in text, repr(text)
        session.double_click(650, 217)
        time.sleep(0.5)
        session.picture(program, "65-column-fitted.png")
        text = saved()
        assert "columns: (auto, 0." in text, repr(text)
        # The lines and the colour of the cells, from the menu.
        session.click(265, 217)
        for keys in ["f", "nr", "oy"]:
            session.hold("Alt_L", "t")
            time.sleep(0.5)
            session.key(keys[0])
            time.sleep(0.6)
            session.picture(program, f"66-table-menu-{keys}.png")
            if keys[1:]:
                session.key(keys[1])
            time.sleep(0.8)
        session.picture(program, "67-table-look.png")
        text = saved()
        assert "table.header(" in text, repr(text)
        assert "stroke: (x: none)" in text and "table.cell(fill: rgb(" in text, repr(text)
    finally:
        program.terminate()
        program.wait(5)


def grey_commands(session: Session) -> None:
    """Commands that can do nothing where the caret is are grey in the menus."""
    document = OUT / "grey.typ"
    document.write_text('Text\n\n#link("https://typst.app")[Site]\n\n#table(\n  columns: 2,\n  [a], [b],\n)\n')
    program = session.start(document)
    actions = Gio.DBusActionGroup.get(session.bus, *session.window_of(program))
    names = ["row-above", "cell-color", "caption", "placement", "open-link", "chapter-up", "chapter-add"]

    def possible() -> set[str]:
        time.sleep(0.8)
        context = GLib.MainContext.default()
        actions.list_actions()
        for _ in range(20):
            context.iteration(False)
            time.sleep(0.02)
        return {name for name in names if actions.get_action_enabled(name)}

    try:
        session.key("Control_L", "Home")
        assert possible() == {"chapter-add"}, possible()
        session.key("Down")
        session.key("Right")
        assert possible() == {"chapter-add", "open-link"}, possible()
        session.key("Down")
        assert possible() == {"chapter-add", "row-above", "cell-color", "caption", "placement"}, possible()
    finally:
        program.terminate()
        program.wait(5)


def sorting(session: Session) -> None:
    """Edit > Paragraph sorts a list and joins paragraphs."""
    document = OUT / "sorting.typ"
    document.write_text("- pears\n- apples\n- figs\n")
    program = session.start(document)

    def command(letters: str) -> str:
        session.hold("Alt_L", "e")
        time.sleep(0.5)
        for letter in letters:
            session.key(letter)
            time.sleep(0.4)
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        session.hold("Alt_L", "e")
        time.sleep(0.6)
        session.picture(program, "95-edit-menu.png")
        session.key("Escape")
        session.key("Escape")
        text = command("gs")
        assert text == "- apples\n- figs\n- pears\n", repr(text)
        text = command("gz")
        assert text == "- pears\n- figs\n- apples\n", repr(text)
    finally:
        program.terminate()
        program.wait(5)


def sections(session: Session) -> None:
    """Sections moved with the keyboard, then by dragging a heading in the outline."""
    document = OUT / "sections.typ"
    document.write_text("= One\n\nfirst\n\n= Two\n\nsecond\n\n== Inside\n\n= Three\n\nthird\n")
    program = session.start(document)

    def order() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        lines = document.read_text().splitlines()
        return " ".join(line for line in lines if line.startswith("="))

    try:
        session.key("Control_L", "Home")
        session.hold("Alt_L", "Page_Down")
        time.sleep(0.6)
        assert order() == "= Two == Inside = One = Three", order()
        session.key("F9")
        time.sleep(0.8)
        session.picture(program, "68-sections.png")
        # The last heading above the first one.
        session.drag((60, 272), (60, 142), hold=0.5)
        time.sleep(0.8)
        session.picture(program, "69-section-dragged.png")
        assert order() == "= Three = Two == Inside = One", order()
    finally:
        program.terminate()
        program.wait(5)


def whole_screen(session: Session) -> None:
    """Full screen without bars, the line being written in the middle, a list from 5."""
    document = OUT / "screen.typ"
    document.write_text("+ first\n+ second\n" + "\nmore\n" * 60)
    program = session.start(document)
    try:
        # The pointer would open one of the menus under it.
        session.click(1000, 800)
        session.key("Control_L", "Home")
        session.hold("Alt_L", "o")
        time.sleep(0.5)
        session.key("l")
        time.sleep(0.5)
        session.key("f")
        time.sleep(1.5)
        session.key("Control_L", "a")
        session.type("5")
        session.key("Return")
        time.sleep(0.8)
        session.key("F11")
        time.sleep(1)
        session.picture(program, "61-full-screen.png")
        session.key("Escape")
        time.sleep(1)
        session.hold("Alt_L", "v")
        time.sleep(0.5)
        session.key("t")
        time.sleep(0.5)
        for _ in range(28):
            session.key("Down")
        session.type("here")
        time.sleep(0.5)
        session.picture(program, "62-typewriter.png")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text.startswith("5. first\n+ second\n"), repr(text[:40])
        assert "here" in text, "the keyboard was lost"
    finally:
        program.terminate()
        program.wait(5)


def margin(session: Session) -> None:
    """A click in the left margin selects the line, dragging more, two clicks the paragraph."""
    document = OUT / "margin.typ"
    words = "Many words for the lines, one after the other. " * 5
    text = f"{words.strip()}\n\nSecond one here.\n\n#table(\n  columns: 2,\n  [a], [b],\n  [c], [d],\n)\n\nEnd.\n"
    document.write_text(text)
    program = session.start(document)

    def left(name: str) -> str:
        """What is left after what is selected goes away, and comes back."""
        session.picture(program, f"margin-{name}.png")
        session.key("Delete")
        time.sleep(0.4)
        session.key("Control_L", "s")
        time.sleep(0.5)
        after = document.read_text()
        session.key("Control_L", "z")
        time.sleep(0.4)
        return after

    try:
        session.click(220, 210)
        after = left("line")
        assert after.startswith("words for") and after.count("Many") == 2, after
        session.drag((220, 210), (230, 229))
        after = left("lines")
        assert after.count("Many words") < 2 and "Second" in after, after
        # Up again, from a line to the one above.
        session.drag((220, 285), (500, 210))
        after = left("up")
        assert "Many" not in after and "Second" not in after and "[a]" in after, after
        session.double_click(220, 229)
        after = left("paragraph")
        assert "Many" not in after and "Second" in after, after
        # On the selection, the right button keeps it.
        session.click(220, 210)
        session.click(215, 212, 0x111)
        session.key("Escape")
        assert left("menu").count("Many") == 2, "the selection was lost"
        session.double_click(220, 229, times=3)
        assert not left("all").strip(), "not all of it"
    finally:
        program.terminate()
        program.wait(5)


def mouse_gestures(session: Session) -> None:
    """Words carried, selected by double click and dragging, pasted with the middle button."""
    document = OUT / "gestures.typ"
    document.write_text("alpha beta gamma delta\n\nsecond line of words\n" + "\nmore\n" * 60)
    program = session.start(document)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text().split("\n\nmore")[0]

    try:
        # "beta" goes to the end of the line, then a copy of it to the second one.
        session.double_click(287, 210)
        session.drag((287, 210), (420, 210))
        text = saved()
        assert text == "alpha gamma delta beta\n\nsecond line of words", repr(text)
        session.picture(program, "56-carried.png")
        # From a word to another, whole, though the pointer stops inside of it.
        session.key("Control_L", "Home")
        session.double_click(262, 210, drag_to=(295, 210))
        session.picture(program, "57-words.png")
        session.type("X")
        text = saved()
        assert text == "X delta beta\n\nsecond line of words", repr(text)
        # What is selected is pasted where the middle button is pressed.
        session.double_click(268, 237)
        time.sleep(0.5)
        session.click(600, 210, button=0x112)
        text = saved()
        assert text == "X delta betasecond\n\nsecond line of words", repr(text)
        # Dragging under the window scrolls the page.
        session.drag((250, 237), (300, 962), hold=1.5)
        session.picture(program, "58-scrolled.png")
        session.key("Delete")
        text = saved()
        assert document.read_text().count("more") < 20, "the page did not scroll"
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def selecting_code(session: Session) -> None:
    """Dragging selects more paragraphs written by code, from anywhere to anywhere."""
    document = OUT / "lorem.typ"
    start = "Start\n\n#lorem(90)\n\n#lorem(80)\n\n#lorem(70)\n\nEnd\n"
    document.write_text(start)
    program = session.start(document)

    def saved_after(*keys: str) -> str:
        session.key(*keys)
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        for name, begin, end, left in (
            ("down", (400, 255), (450, 400), "Start\n\n#lorem(70)\n\nEnd\n"),
            ("up", (450, 400), (400, 255), "Start\n\n#lorem(70)\n\nEnd\n"),
            ("from-text", (246, 210), (450, 400), "#lorem(70)\n\nEnd\n"),
        ):
            session.drag(begin, end)
            session.picture(program, f"99-lorem-{name}.png")
            text = saved_after("Delete")
            # An empty line stays where the caret is.
            assert text.split() == left.split(), (name, text)
            text = saved_after("Control_L", "z")
            assert text == start, (name, text)
            session.key("Control_L", "Home")
    finally:
        program.terminate()
        program.wait(5)


def typing_after_commands(session: Session) -> None:
    """What is typed after any command given with the mouse goes on the page."""
    document = OUT / "after.typ"
    start = "First paragraph here.\n\nSecond paragraph here.\n"
    document.write_text(start)
    program = session.start(document)
    lost = []

    def check(name: str, before: int) -> None:
        session.type("k")
        session.key("Control_L", "s")
        time.sleep(0.5)
        now = document.read_text().count("k")
        if now != before + 1:
            lost.append((name, before, now))
            session.picture(program, f"lost-{name}.png")
            session.key("Escape")

    def page(x: int = 300) -> int:
        """Puts the caret among the words, with nothing selected."""
        session.click(x, 214)
        return document.read_text().count("k")

    try:
        bar = {
            "undo": 136, "redo": 170, "bold": 420, "center": 601, "bullets": 748,
            "outline": 1009, "outline-off": 1009,
        }
        for name, x in bar.items():
            # The open outline moves the page: at 300 there is its margin, which selects lines.
            before = page(640 if name == "outline-off" else 300)
            if name == "outline-off":
                session.picture(program, "55-outline.png")
            if name in ("undo", "redo"):
                session.type("q")
                before = document.read_text().count("k")
            session.click(x, 63)
            time.sleep(0.2)
            check(name, before)
        for name, x in {"link": 827, "image": 861, "table": 895, "setup": 1077, "position": 703, "styles": 248, "sizes": 372}.items():
            before = page()
            session.click(x, 63)
            time.sleep(0.8)
            session.key("Escape")
            time.sleep(0.5)
            check(name, before)
        for name, x in {"file": 26, "edit": 68, "view": 115, "document": 183, "insert": 256, "format": 316, "tables": 376}.items():
            before = page()
            session.click(x, 23)
            time.sleep(0.4)
            session.key("Escape")
            time.sleep(0.4)
            check(f"menu-{name}", before)
        for name, x, y in [("zoom-in", 1072, 985), ("zoom-label", 1027, 985), ("page-number", 868, 983), ("desk", 60, 500)]:
            before = page()
            session.click(x, y)
            time.sleep(0.4)
            if name == "zoom-label":
                session.key("Escape")
                time.sleep(0.4)
            check(name, before)
        before = page()
        session.click(325, 63)
        session.key("Control_L", "a")
        session.type("14")
        session.key("Return")
        time.sleep(0.4)
        check("size", before)
        before = page()
        session.key("Control_L", "f")
        time.sleep(0.4)
        session.type("para")
        session.key("Escape")
        time.sleep(0.4)
        session.key("Right")
        check("find", before)
        session.picture(program, "55-after.png")
        assert not lost, f"typing lost after {lost}"
    finally:
        program.terminate()
        program.wait(5)


def packages(session: Session) -> None:
    """A package and an example of its use from the list, without the internet."""
    cache = Path(session.env["XDG_CACHE_HOME"])
    (cache / "scrptor").mkdir(parents=True, exist_ok=True)
    (cache / "scrptor/universe.json").write_text(
        '[{"name": "other", "version": "1.0.0", "description": "Something else"},'
        '{"name": "stars", "version": "1.0.0", "description": "Draws stars"},'
        '{"name": "sheet", "version": "1.0.0", "description": "A sheet",'
        ' "template": {"path": "template", "entrypoint": "main.typ"}}]'
    )
    for name, example in [("stars", '#import "@preview/stars:0.9.0": star\n#star(3)'), ("sheet", "A")]:
        folder = cache / f"typst/packages/preview/{name}/1.0.0"
        (folder / "template").mkdir(parents=True, exist_ok=True)
        (folder / "typst.toml").write_text(
            f'[package]\nname = "{name}"\nversion = "1.0.0"\nentrypoint = "lib.typ"\n'
            '[template]\npath = "template"\nentrypoint = "main.typ"\n'
        )
        (folder / "lib.typ").write_text('#let star(n) = "*" * n')
        (folder / "template/main.typ").write_text("From the template")
        (folder / "README.md").write_text(f"# {name}\n\nHow to use it:\n\n```typ\n{example}\n```\n")
    document = OUT / "packages.typ"
    document.write_text("Text")
    program = session.start(document)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        session.key("Control_L", "End")
        session.click(256, 23)
        time.sleep(0.5)
        session.key("Up")
        session.key("Return")
        time.sleep(1.5)
        session.type("stars")
        time.sleep(1.5)
        session.picture(program, "60-packages.png")
        session.key("Return")
        time.sleep(1.5)
        text = saved()
        assert text == '#import "@preview/stars:1.0.0": star\n\nText', repr(text)
        # Enter right after the letters takes what they find.
        shutil.rmtree(OUT / "sheet", ignore_errors=True)
        session.key("Control_L", "Shift_L", "t")
        time.sleep(1)
        session.key("End")
        session.key("Return")
        time.sleep(1.5)
        session.type("sheet")
        session.key("Return")
        time.sleep(2)
        made = OUT / "sheet/main.typ"
        assert made.exists() and made.read_text() == "From the template"
    finally:
        program.terminate()
        program.wait(5)


def save_first(session: Session) -> None:
    """A new document has no folder yet: images and bibliographies each say why they need it."""
    program = session.start()
    try:
        for name, key in (("image", "i"), ("citation", "c")):
            session.key("Control_L", "Alt_L", key)
            time.sleep(0.8)
            session.picture(program, f"98-save-first-{name}.png")
            session.key("Escape")
            time.sleep(0.6)
        image, citation = (
            GdkPixbuf.Pixbuf.new_from_file(str(OUT / f"98-save-first-{name}.png")).get_pixels()
            for name in ("image", "citation")
        )
        assert image != citation, "the same reason for images and citations"
    finally:
        program.terminate()
        program.wait(5)


def link_to_a_file(session: Session) -> None:
    """An address that is not of the web is shown before it is opened."""
    document = OUT / "file-link.typ"
    document.write_text('#link("file:///etc/hostname")[words] after\n')
    program = session.start(document)
    try:
        session.picture(program, "96-link-before.png")
        session.key("Control_L", "Home")
        session.key("Right")
        session.remote("NotifyKeyboardKeysym", GLib.Variant("(ub)", (Gdk.KEY_Control_L, True)))
        session.click(262, 210)
        session.remote("NotifyKeyboardKeysym", GLib.Variant("(ub)", (Gdk.KEY_Control_L, False)))
        time.sleep(1)
        session.picture(program, "96-link-asked.png")
        picture = GdkPixbuf.Pixbuf.new_from_file(str(OUT / "96-link-asked.png"))
        corner = picture.new_subpixbuf(20, 500, 1, 1).copy().get_pixels()[:3]
        before = GdkPixbuf.Pixbuf.new_from_file(str(OUT / "96-link-before.png"))
        light = before.new_subpixbuf(20, 500, 1, 1).copy().get_pixels()[:3]
        assert sum(corner) < sum(light), "no question over the window"
        session.key("Escape")
        assert program.poll() is None
    finally:
        program.terminate()
        program.wait(5)


def windows_by_keys(session: Session) -> None:
    """Escape closes a window that asks for something; Enter in its last field accepts it."""
    document = OUT / "by-keys.typ"
    document.write_text("= Sea\n\nText")
    program = session.start(document)
    try:
        session.key("Control_L", "End")
        for keys in (["r"], ["r", "s", "e"]):
            session.key("Control_L", "Alt_L", keys[0])
            time.sleep(1)
            for key in keys[1:]:
                session.key(key)
            session.key("Escape")
            time.sleep(0.8)
        session.type(" A")
        session.key("Control_L", "Alt_L", "t")
        time.sleep(1)
        # The first number has the keys, and it is all selected.
        session.type("2")
        session.click(492, 613)  # the caption
        session.type("Cap")
        session.picture(program, "32-caption-by-keys.png")
        session.key("Return")
        time.sleep(1)
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text.startswith("#show") and "= Sea\n\nText A\n\n#figure(table(\n  columns: (1fr, 1fr),\n" in text, repr(text)
        assert "caption: [Cap]" in text, repr(text)
    finally:
        program.terminate()
        program.wait(5)


def references(session: Session) -> None:
    """Cross-reference, citation from a new bibliography and formula."""
    folder = OUT / "references-test"
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir()
    (OUT / "books.bib").write_text(
        "@book{rossi, author={Rossi, Anna}, title={First Title}, date={1999}, publisher={P}}\n"
        "@book{verdi, author={Verdi, Ugo}, title={Second Title}, date={2001}, publisher={P}}\n"
    )
    document = folder / "references.typ"
    document.write_text("= Apples\n\n= Pears\n\nText")
    program = session.start(document)
    try:
        session.key("Control_L", "End")
        session.key("Control_L", "Alt_L", "r")
        time.sleep(1.5)
        session.type("pear")
        time.sleep(0.5)
        session.picture(program, "31-reference.png")
        session.key("Return")
        time.sleep(1)
        session.key("Control_L", "Alt_L", "c")
        time.sleep(1.5)
        session.type(str(OUT / "books.bib"))
        time.sleep(0.5)
        session.key("Return")
        time.sleep(2.5)
        session.type("verdi")
        time.sleep(0.5)
        session.key("Return")
        time.sleep(1)
        session.key("Control_L", "Alt_L", "m")
        time.sleep(0.8)
        session.type("y^2")
        time.sleep(0.8)
        session.picture(program, "32-formula.png")
        session.key("Escape")
        session.type(" end")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text == (
            "= Apples\n\n= Pears <pears>\n\nText#link(<pears>)[Pears]#cite(<verdi>)$y^2$ end"
            '\n\n#bibliography("books.bib")\n'
        ), repr(text)
    finally:
        program.terminate()
        program.wait(5)


def looks(session: Session) -> None:
    """Size of a word from the dialog, alignment from the keyboard."""
    document = OUT / "looks.typ"
    document.write_text("One two\n\nThree")
    program = session.start(document)
    try:
        # In the word: at its edge the size would be for what is typed next.
        session.key("Right")
        session.key("Control_L", "d")
        time.sleep(1)
        session.key("Control_L", "a")
        session.type("20")
        time.sleep(0.4)
        session.picture(program, "33-character.png")
        session.key("Return")
        time.sleep(0.8)
        session.key("Control_L", "e")
        time.sleep(0.6)
        session.picture(program, "34-looks.png")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text == "#align(center)[#text(size: 20pt)[One] two]\n\nThree", repr(text)
    finally:
        program.terminate()
        program.wait(5)


def under_a_table(session: Session) -> None:
    """Writing under a table that ends the document, with the code panel open."""
    document = OUT / "under.typ"
    document.write_text("#table(columns: 2, [a], [b])\n")
    program = session.start(document)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        session.click(400, 574)
        session.type("one")
        session.key("Return")
        session.key("Control_L", "Shift_L", "k")
        time.sleep(0.6)
        session.key("Escape")
        session.type("two")
        session.key("Control_L", "Shift_L", "k")
        time.sleep(0.6)
        # Back to the page, with the panel open.
        session.click(400, 674)
        session.key("Control_L", "End")
        session.type("three")
        time.sleep(0.6)
        session.picture(program, "50-live-code.png")
        # What was written on the page is in the panel too: nothing gets lost.
        session.click(950, 574)
        session.key("Control_L", "End")
        session.type("4")
        time.sleep(0.6)
        text = saved()
        assert text.strip() == (
            "#table(columns: 2, [a], [b])\n\none\n\ntwothree4"
        ) or text.strip() == "#table(columns: 2, [a], [b])\n\none\n\ntwothree\n4", repr(text)
    finally:
        program.terminate()
        program.wait(5)


def sizes(session: Session) -> None:
    """Size of the selected text, typed in the toolbar and chosen from its list."""
    document = OUT / "sizes.typ"
    document.write_text("One two")
    program = session.start(document)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        session.double_click(258, 212)
        session.picture(program, "47-size.png")
        session.click(325, 63)
        session.type("20")
        session.key("Return")
        time.sleep(0.5)
        text = saved()
        assert text == "#text(size: 20pt)[One] two", repr(text)
        session.click(372, 63)
        time.sleep(0.6)
        session.picture(program, "48-size-list.png")
        session.key("Home")
        session.key("Return")
        time.sleep(0.5)
        session.picture(program, "49-size-chosen.png")
        text = saved()
        assert text == "#text(size: 8pt)[One] two", repr(text)
        # Left without Enter: the size of the text is back, and nothing changes.
        session.key("Control_L", "f")
        session.picture(program, "49-size-before.png")
        session.click(325, 63)
        session.type("77")
        session.click(380, 106)
        time.sleep(0.5)
        session.picture(program, "49-size-left.png")

        def field(name: str) -> bytes:
            image = GdkPixbuf.Pixbuf.new_from_file(str(OUT / name))
            data, row, size = image.get_pixels(), image.get_rowstride(), image.get_n_channels()
            return b"".join(data[y * row + 306 * size:y * row + 350 * size] for y in range(50, 76))

        assert field("49-size-before.png") == field("49-size-left.png"), "77 is still there"
        session.key("Escape")
        assert saved() == text
    finally:
        program.terminate()
        program.wait(5)


def writing(session: Session) -> None:
    """Empty lines, tabs, alignment that goes on, and code that does not work."""
    document = OUT / "writing.typ"
    document.write_text("= #outline()\n\nend")
    program = session.start(document)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        time.sleep(0.5)
        session.picture(program, "45-broken-code.png")
        # The rest of the page still answers to the mouse and the keyboard.
        session.click(292, 254)
        session.key("Control_L", "End")
        session.key("Return")
        session.key("Return")
        session.key("Return")
        session.key("Tab")
        session.type("a")
        session.key("Return")
        session.key("Control_L", "e")
        session.type("b")
        session.key("Return")
        session.type("c")
        time.sleep(0.6)
        session.picture(program, "46-writing.png")
        text = saved()
        assert text == (
            "= #outline()\n\nend\n\n~\n\n~\n\n#h(1.25cm)a\n\n"
            "#align(center)[b\n\nc]"
        ), repr(text)
        # After End, what is typed is outside of the format.
        session.key("Return")
        session.type("a live view")
        session.key("Shift_L", "Control_L", "Left")
        session.key("Control_L", "i")
        session.key("End")
        session.type("?")
        text = saved()
        assert text.endswith("c\n\na live _view_?]"), repr(text)
        # Justified lines, also in the paragraph that follows.
        session.key("Return")
        session.type(("words " * 25).strip())
        session.key("Control_L", "j")
        session.key("Return")
        session.type("d")
        time.sleep(0.6)
        session.picture(program, "46-justified.png")
        text = saved()
        assert "#par(justify: true)[words " in text, repr(text)
        assert text.endswith("words]\n\n#par(justify: true)[d]"), repr(text)
        # The whole paragraph goes over the one above.
        session.key("Alt_L", "Up")
        text = saved()
        assert text.endswith("words]"), repr(text)
        session.key("Alt_L", "Down")
        session.key("Shift_L", "Control_L", "d")
        text = saved()
        assert text.endswith("\n\n#par(justify: true)[d]\n\n#par(justify: true)[d]"), repr(text)
    finally:
        program.terminate()
        program.wait(5)


def between_programs(session: Session) -> None:
    """What is copied keeps its formats in another program, or loses them on request."""
    first, second = OUT / "copied.typ", OUT / "pasted.typ"
    first.write_text("= Title\n\nSome *bold* words.\n\n- one\n- two\n\n#table(columns: 2, [a], [b])")
    second.write_text("Start\n\n")
    source = session.start(first)
    try:
        session.key("Control_L", "a")
        session.key("Control_L", "c")
        time.sleep(0.5)
        # Another process: it only has what is in the clipboard.
        program = session.start(second)
        try:
            session.key("Control_L", "End")
            session.key("Return")
            session.key("Control_L", "v")
            time.sleep(1)
            session.picture(program, "47-pasted.png")
            session.key("Control_L", "s")
            time.sleep(0.6)
            text = second.read_text()
            assert "= Title\n\nSome *bold* words.\n\n- one\n- two\n\n#figure(table(" in text, repr(text)
            session.key("Control_L", "z")
            session.key("Control_L", "Shift_L", "v")
            time.sleep(1)
            session.key("Control_L", "s")
            time.sleep(0.6)
            text = second.read_text()
            assert "Some bold words." in text and "= Title" not in text, repr(text)
        finally:
            program.terminate()
            program.wait(5)
    finally:
        source.terminate()
        source.wait(5)


CLIPBOARD = """
import sys
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gdk, GLib, Gtk

def offer(window):
    files = [(kind, open(path, "rb").read()) for kind, path in zip(sys.argv[1::2], sys.argv[2::2])]
    parts = [Gdk.ContentProvider.new_for_bytes(kind, GLib.Bytes.new(data)) for kind, data in files]
    window.get_clipboard().set_content(Gdk.ContentProvider.new_union(parts))
    return True

def open_window(program):
    window = Gtk.ApplicationWindow(application=program)
    keys = Gtk.EventControllerKey()
    keys.connect("key-pressed", lambda *_: offer(window))
    window.add_controller(keys)
    window.present()

program = Gtk.Application()
program.connect("activate", open_window)
program.run([])
"""


@contextmanager
def another_program(session: Session, **offered: str | bytes):
    """A program that copied something: `text_html="..."` is its text/html."""
    script = OUT / "clipboard.py"
    script.write_text(CLIPBOARD)
    arguments = []
    for kind, data in offered.items():
        file = OUT / f"clipboard-{kind}"
        file.write_bytes(data if isinstance(data, bytes) else data.encode())
        arguments += [kind.replace("_", "/"), str(file)]
    program = subprocess.Popen([sys.executable, script, *arguments], env=session.env)
    time.sleep(1.5)
    session.key("a")  # the first one only wakes the keyboard up
    session.key("a")
    time.sleep(0.4)
    try:
        yield
    finally:
        program.terminate()
        program.wait(5)


def from_other_programs(session: Session) -> None:
    """Paragraphs with a note from Word, and an image copied in a browser."""
    document = OUT / "from-others.typ"
    document.write_text("Before\n\nAfter\n")

    def pasted() -> str:
        program = session.start(document)
        try:
            session.key("Control_L", "Home")
            session.key("Down")
            session.key("Home")
            session.key("Control_L", "v")
            time.sleep(1)
            session.key("Control_L", "s")
            time.sleep(0.6)
            text = document.read_text()
            session.key("Control_L", "z")
            session.key("Control_L", "s")
            time.sleep(0.6)
            assert document.read_text() == "Before\n\nAfter\n", document.read_text()
            assert program.poll() is None, "the program crashed"
            return text
        finally:
            program.terminate()
            program.wait(5)

    note = "<a style='mso-footnote-id:ftn1' href=\"#{}\" name=\"{}\"><span>[1]</span></a>"
    html = (
        "<html><body lang=EN-GB><!--StartFragment--><p class=MsoNormal>Some <b>words</b><o:p></o:p></p>"
        f"<p class=MsoNormal>With a note{note.format('_ftn1', '_ftnref1')}.<o:p></o:p></p><!--EndFragment-->"
        "<div style='mso-element:footnote-list'><hr><div style='mso-element:footnote' id=ftn1>"
        f"<p class=MsoFootnoteText>{note.format('_ftnref1', '_ftn1')} Its text.<o:p></o:p></p></div></div>"
        "</body></html>"
    )
    plain = "Some words\r\nWith a note[1].\r\n"
    with another_program(session, text_html=html, text_plain=plain):
        text = pasted()
    want = "Before\n\nSome *words*\n\nWith a note#footnote[Its text.].\n\nAfter\n"
    assert text == want, repr(text)

    pixels = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, False, 8, 40, 20)
    pixels.fill(0xCC0000FF)
    pixels.savev(str(OUT / "copied.png"), "png", [], [])
    with another_program(session, text_html="<img src='https://example.org/a.png'>",
                         image_png=(OUT / "copied.png").read_bytes()):
        text = pasted()
    assert "#figure(image(" in text or "#image(" in text, repr(text)


def raw_text(session: Session) -> None:
    """Code is written on the page, among the words and in a block."""
    document = OUT / "raw.typ"
    document.write_text("Start.\n\n")
    program = session.start(document)
    try:
        session.key("Control_L", "End")
        session.key("Return")
        session.type("Call `f(#x)` now")
        session.key("Return")
        session.type("```rust")
        session.key("Return")
        session.type("fn a() {")
        session.key("Return")
        session.key("Tab")
        session.type("b")
        session.key("Return")
        session.key("Return")
        session.type("}")
        time.sleep(0.8)
        # Up over the empty line.
        session.key("Up")
        session.key("Up")
        session.key("End")
        session.type("();")
        time.sleep(0.8)
        session.picture(program, "48-code.png")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert "Call `f(#x)` now\n\n```rust\nfn a() {\n  b();\n  \n  }\n```" in text, repr(text)
    finally:
        program.terminate()
        program.wait(5)


def letters(session: Session) -> None:
    """Capitals, highlighted words and signs from the window."""
    document = OUT / "letters.typ"
    document.write_text("some words here\n\n")
    program = session.start(document)
    try:
        session.key("Control_L", "Home")
        session.key("Shift_L", "Control_L", "Right")
        session.key("Shift_L", "F3")
        session.key("Control_L", "Shift_L", "h")
        time.sleep(0.5)
        session.key("Control_L", "End")
        session.key("Control_L", "Alt_L", "s")
        time.sleep(0.8)
        session.picture(program, "49-symbols.png")
        session.key("Tab")
        session.key("Tab")
        session.key("Return")
        time.sleep(0.8)
        session.type("10")
        session.key("Control_L", "Shift_L", "space")
        session.type("km")
        session.picture(program, "50-letters.png")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text.startswith("#highlight[Some] words here"), repr(text)
        assert "10~km" in text, repr(text)
    finally:
        program.terminate()
        program.wait(5)


def templates(session: Session) -> None:
    """A new document from a template, in its own window."""
    document = OUT / "templates.typ"
    document.write_text("Text")
    program = session.start(document)
    try:
        session.key("Control_L", "Shift_L", "t")
        time.sleep(1)
        session.picture(program, "34-templates.png")
        session.key("Right")
        time.sleep(0.5)
        session.key("Return")
        time.sleep(3)
        session.picture(program, "35-template.png")
        # The second one, which is saved with its name.
        session.key("Control_L", "s")
        time.sleep(1.5)
        session.key("Control_L", "a")
        made = OUT / "from-template.typ"
        made.unlink(missing_ok=True)
        session.type(str(made))
        session.key("Return")
        time.sleep(1.5)
        assert "Title of the Report" in made.read_text()
        assert document.read_text() == "Text"
    finally:
        program.terminate()
        program.wait(5)


def new_book(session: Session) -> None:
    """The template of a book makes a folder, and never writes where there is something."""
    base = OUT / "new-book-test"
    shutil.rmtree(base, ignore_errors=True)
    (base / "taken").mkdir(parents=True)
    (base / "taken/book.typ").write_text("mine")
    document = base / "letter.typ"
    document.write_text("Text")
    program = session.start(document)

    def make(name: str) -> None:
        session.key("Control_L", "Shift_L", "t")
        time.sleep(1)
        for _ in range(3):
            session.key("Right")
            time.sleep(0.3)
        session.picture(program, "68-templates.png")
        session.key("Return")
        time.sleep(1.5)
        session.key("Control_L", "a")
        session.type(str(base / name))
        time.sleep(0.5)
        session.key("Return")
        time.sleep(3)

    try:
        make("taken/book.typ")
        session.key("Escape")  # the question about replacing, or what was refused
        time.sleep(0.5)
        for _ in range(2):
            session.key("Escape")
            time.sleep(0.5)
        assert (base / "taken/book.typ").read_text() == "mine"
        assert len(list((base / "taken").iterdir())) == 1
        make("valley")
        session.picture(program, "68-new-book.png")
        session.key("Control_L", "End")
        session.type(" More.")
        session.key("Control_L", "s")
        time.sleep(1)
        files = sorted(str(p.relative_to(base / "valley")) for p in (base / "valley").rglob("*.*"))
        assert files == ["book.typ", "books.bib", "chapters/01-the-first-day.typ", "chapters/02-the-road-back.typ"], files
        assert document.read_text() == "Text"
        assert "More." in (base / "valley/chapters/02-the-road-back.typ").read_text()
    finally:
        program.terminate()
        program.wait(5)


def outline(session: Session) -> None:
    """The panel with the headings leads to them; page and words are counted."""
    document = OUT / "outline.typ"
    sections = [f"{'=' * (1 + n % 2)} Part {n}\n\n{'word ' * 300}" for n in range(1, 13)]
    document.write_text("\n\n".join(sections))
    program = session.start(document)
    try:
        session.key("F9")
        time.sleep(0.8)
        # The tenth row, then writing goes on in the heading.
        session.click(110, 158 + 9 * 38)
        time.sleep(1)
        session.type("X")
        time.sleep(0.8)
        session.picture(program, "36-outline.png")
        session.key("Control_L", "s")
        time.sleep(0.6)
        assert "XPart 10" in document.read_text()
        # Without headings the panel says what it is for.
        session.key("Control_L", "a")
        session.key("Delete")
        time.sleep(1)
        session.picture(program, "36-outline-empty.png")
        image = GdkPixbuf.Pixbuf.new_from_file(str(OUT / "36-outline-empty.png"))
        data, row, size = image.get_pixels(), image.get_rowstride(), image.get_n_channels()
        shades = {data[y * row + x * size] for y in range(125, 185) for x in range(10, 210)}
        assert max(shades) - min(shades) > 60, "the empty outline says nothing"
    finally:
        program.terminate()
        program.wait(5)


def spelling(session: Session) -> None:
    """Wrong words are underlined; the right button corrects them."""
    # The private data folder of this session: see run.sh.
    folder = Path(os.environ["XDG_DATA_HOME"]) / "scrptor" / "dictionaries"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "en.aff").write_text("SET UTF-8\nTRY aeiou\n")
    (folder / "en.dic").write_text("3\nhouse\ntree\nthe\n")
    document = OUT / "spelling.typ"
    document.write_text("housse the tree\n\nscrptor tree")
    program = session.start(document)
    try:
        time.sleep(1.5)
        session.click(265, 210, 0x111)
        time.sleep(0.8)
        session.picture(program, "37-spelling.png")
        session.key("Down")
        session.key("Return")
        time.sleep(0.8)
        session.click(265, 236, 0x111)
        time.sleep(0.8)
        # No suggestion here: the first item adds the word.
        session.key("Down")
        session.key("Return")
        time.sleep(0.8)
        session.picture(program, "38-corrected.png")
        session.key("Control_L", "s")
        time.sleep(0.6)
        text = document.read_text()
        assert text == "house the tree\n\nscrptor tree", repr(text)
        words = (folder.parent / "words.txt").read_text()
        assert words == "scrptor\n", repr(words)
    finally:
        program.terminate()
        program.wait(5)


def small_book(name: str) -> Path:
    """A main file with two chapters, the first pages of an invented book."""
    folder = OUT / name
    shutil.rmtree(folder, ignore_errors=True)
    (folder / "chapters").mkdir(parents=True)
    (folder / "chapters/01-river.typ").write_text("= The River\n\nWater from the hills.\n")
    (folder / "chapters/02-mill.typ").write_text("= The Mill\n\nWheels in the water.\n")
    (folder / "book.typ").write_text(
        '#set page(paper: "a4")\n#set text(lang: "en")\n\nThe Valley\n\n'
        '#include "chapters/01-river.typ"\n\n#include "chapters/02-mill.typ"\n'
    )
    return folder


def included(session: Session) -> None:
    """A click or the arrows go to the text of another file, that is written there."""
    book = small_book("included-test")
    river, mill, main = (book / n for n in ("chapters/01-river.typ", "chapters/02-mill.typ", "book.typ"))
    texts = {file: file.read_text() for file in (river, mill, main)}

    def saved(**changed: str) -> None:
        session.key("Control_L", "s")
        time.sleep(0.8)
        for name, file in (("river", river), ("mill", mill), ("main", main)):
            want = changed.get(name, texts[file])
            assert file.read_text() == want, (name, file.read_text())
            texts[file] = want

    program = session.start(main)
    try:
        session.picture(program, "39-book.png")
        # Down from the main file, through the first chapter, to the second.
        session.key("Control_L", "Home")
        session.key("End")
        session.type("!")
        session.key("Down")
        session.key("End")
        session.type("1")
        session.picture(program, "39-chapter.png")
        for _ in range(2):
            session.key("Down")
        session.key("End")
        session.type("2")
        saved(main=texts[main].replace("Valley", "Valley!"), river=texts[river].replace("River", "River1"),
              mill=texts[mill].replace("Mill", "Mill2"))
        # Left from the start of a file is the end of the one before, and back.
        session.key("Home")
        session.key("Left")
        session.type("q")
        session.key("Right")
        session.type("w")
        saved(river=texts[river].replace("hills.", "hills.q"), mill=texts[mill].replace("= The", "= wThe"))
        # Undo goes back in the order things were done, whatever the file.
        for _ in range(2):
            session.key("Control_L", "z")
            time.sleep(0.3)
        saved(river=texts[river].replace("q", ""), mill=texts[mill].replace("w", "", 1))
        session.key("Control_L", "Shift_L", "z")
        saved(river=texts[river].replace("hills.", "hills.q"))
        session.key("Control_L", "End")
        session.type(" End")
        saved(mill=texts[mill].replace("water.", "water. End"))
        session.key("Control_L", "Home")
        session.type("In ")
        saved(main=texts[main].replace("The Valley", "In The Valley"))
        # A click in the text of a chapter, where the word is on the page.
        session.key("Control_L", "f")
        session.type("hills")
        time.sleep(0.6)
        session.key("Escape")
        x, y = highlight_centre(session, program)
        session.key("Control_L", "Home")
        session.click(x, y)
        session.picture(program, "39-clicked.png")
        session.type("X")
        session.double_click(x, y)
        session.key("Delete")
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert "hi" not in river.read_text(), river.read_text()
        assert "Water from the" in river.read_text(), river.read_text()
        assert main.read_text() == texts[main], "the wrong file changed"
        # What is left of it is carried to the next chapter, and one Undo brings it back.
        before = [file.read_text() for file in (river, mill)]
        session.double_click(265, y)
        session.drag((265, y), (270, y + 88))
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert "Water" not in river.read_text() and "Water" in mill.read_text(), mill.read_text()
        session.key("Control_L", "z")
        time.sleep(0.4)
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert [file.read_text() for file in (river, mill)] == before
        # A selection that goes on the next chapter has all of this one, up to its end.
        session.click(600, y)
        session.drag((300, y), (270, y + 88))
        session.type("Z")
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert river.read_text().rstrip().endswith("Z") and ".q" not in river.read_text(), river.read_text()
        assert mill.read_text() == before[1], mill.read_text()
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def book_files(session: Session) -> None:
    """Saving, closing, recovery and changes of other programs, for each file of a book."""
    book = small_book("book-files-test")
    river, mill, main = (book / n for n in ("chapters/01-river.typ", "chapters/02-mill.typ", "book.typ"))
    # A chapter opens in its book.
    program = session.start(mill)
    try:
        session.type("A ")
        session.key("Control_L", "Home")
        session.type("B ")
        session.picture(program, "60-opened.png")
        # Closing asks about both, by name.
        session.key("Control_L", "w")
        time.sleep(0.8)
        session.picture(program, "60-closing.png")
        session.key("Escape")
        time.sleep(0.5)
        assert program.poll() is None
        time.sleep(6)
    finally:
        program.kill()
        program.wait(5)
    assert "A " not in mill.read_text()
    program = session.start(recover=True)
    try:
        session.picture(program, "60-recovery.png")
        session.key("Return")
        time.sleep(3)
        session.key("Shift_L")
        session.picture(program, "60-recovered.png")
        session.key("Control_L", "s")
        time.sleep(1)
        assert mill.read_text().startswith("= A The Mill"), mill.read_text()
        assert "B The Valley" in main.read_text(), main.read_text()
        left = list(Path(session.env["XDG_DATA_HOME"]).rglob("*.typ"))
        assert not left, f"copies left behind: {left}"
    finally:
        program.terminate()
        program.wait(5)
    # Another program changes a chapter that is open but not active.
    program = session.start(river)
    try:
        session.type("C")
        session.key("Control_L", "Home")
        session.key("Control_L", "s")
        time.sleep(0.8)
        river.write_text("= Changed\n")
        session.key("Control_L", "n")  # a new window: coming back looks at the files
        time.sleep(2)
        session.key("Control_L", "w")
        time.sleep(1.5)
        session.picture(program, "60-changed.png")
        session.type("D ")
        session.key("Control_L", "s")
        time.sleep(1)
        assert river.read_text() == "= Changed\n", "what another program wrote was lost"
        assert "D B The Valley" in main.read_text(), main.read_text()
    finally:
        program.terminate()
        program.wait(5)


def which_book(session: Session) -> None:
    """A chapter of two books: it is asked once, and it can be opened alone."""
    book = small_book("which-book-test")
    river = book / "chapters/01-river.typ"
    (book / "short.typ").write_text('Short\n\n#include "chapters/01-river.typ"\n')
    program = session.start(river)
    try:
        session.picture(program, "61-which.png")
        session.type("short")
        session.key("Return")
        time.sleep(2)
        session.picture(program, "61-short.png")
        session.key("Control_L", "Home")
        session.type("Very ")
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert (book / "short.typ").read_text().startswith("Very Short")
    finally:
        program.terminate()
        program.wait(5)
    # Not asked again.
    program = session.start(river, recover=True)
    try:
        session.type("Z")
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert river.read_text().startswith("= ZThe River"), river.read_text()
        session.hold("Alt_L", "d")
        time.sleep(0.5)
        session.picture(program, "61-menu.png")
        session.key("l")
        time.sleep(2)
        session.key("Control_L", "Home")
        session.type("Y")
        session.picture(program, "61-alone.png")
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert river.read_text().startswith("= YZThe River"), river.read_text()
    finally:
        program.terminate()
        program.wait(5)


def chapters(session: Session) -> None:
    """The panel of a book: going to a file, adding, moving, renaming, taking away."""
    book = small_book("chapters-test")
    main = book / "book.typ"
    program = session.start(main)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.8)
        text = main.read_text()
        return " ".join(re.findall(r'include "chapters/(.*?)\.typ"', text))

    try:
        session.key("F9")
        time.sleep(1)
        session.picture(program, "62-panel.png")
        # Down to the file of the second chapter: the main file, a file and its heading.
        session.click(110, 156 + 3 * 38)
        time.sleep(0.6)
        session.type("New ")
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert (book / "chapters/02-mill.typ").read_text().startswith("= New The Mill")
        session.hold("Alt_L", "d")
        session.key("c")
        time.sleep(0.4)
        session.picture(program, "62-menu.png")
        session.key("u")
        time.sleep(0.8)
        assert saved() == "02-mill 01-river", saved()
        session.key("Control_L", "z")
        assert saved() == "01-river 02-mill", saved()
        # A new one after the first.
        session.click(110, 156 + 38)
        session.hold("Alt_L", "d")
        session.key("c")
        time.sleep(0.4)
        session.key("a")
        time.sleep(0.8)
        session.type("An Old Bridge")
        session.picture(program, "62-new.png")
        session.key("Return")
        time.sleep(1.5)
        session.type("Stones.")
        time.sleep(0.8)
        session.picture(program, "62-added.png")
        assert saved() == "01-river 03-an-old-bridge 02-mill", saved()
        bridge = book / "chapters/03-an-old-bridge.typ"
        assert bridge.read_text() == "= An Old Bridge\n\nStones.", repr(bridge.read_text())
        # Another name, on disk and in the book, and back.
        session.hold("Alt_L", "d")
        session.key("c")
        time.sleep(0.4)
        session.key("r")
        time.sleep(0.8)
        session.key("Control_L", "a")
        session.type("bridge")
        session.key("Return")
        time.sleep(1.5)
        assert (book / "chapters/bridge.typ").exists() and not bridge.exists()
        assert '"chapters/bridge.typ"' in main.read_text(), main.read_text()
        session.picture(program, "62-renamed.png")
        session.key("Control_L", "z")
        time.sleep(1.5)
        assert bridge.exists() and '"chapters/03-an-old-bridge.typ"' in main.read_text(), main.read_text()
        session.key("Control_L", "Shift_L", "z")
        time.sleep(1.5)
        assert (book / "chapters/bridge.typ").exists() and '"chapters/bridge.typ"' in main.read_text()
        # Taken away: the file stays.
        session.click(110, 156 + 3 * 38)
        session.hold("Alt_L", "d")
        session.key("c")
        time.sleep(0.4)
        session.key("t")
        time.sleep(1)
        session.picture(program, "62-taken.png")
        assert saved() == "01-river 02-mill", saved()
        assert (book / "chapters/bridge.typ").exists()
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def chapters_by_keys(session: Session) -> None:
    """The panel of a book without the mouse."""
    book = small_book("chapters-keys-test")
    program = session.start(book / "book.typ")

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.8)
        return " ".join(re.findall(r'include "chapters/(.*?)\.typ"', (book / "book.typ").read_text()))

    try:
        session.key("F9")
        time.sleep(0.8)
        session.key("F6")
        session.key("Down")
        time.sleep(0.5)
        session.hold("Alt_L", "Down")
        time.sleep(1)
        session.picture(program, "64-moved.png")
        assert saved() == "02-mill 01-river", saved()
        # The keyboard is still on the same file.
        session.hold("Alt_L", "Up")
        time.sleep(1)
        assert saved() == "01-river 02-mill", saved()
        session.hold("Shift_L", "F10")
        time.sleep(0.6)
        session.picture(program, "64-menu.png")
        session.key("Escape")
        time.sleep(0.5)
        session.key("Delete")
        time.sleep(1)
        session.picture(program, "64-taken.png")
        assert saved() == "02-mill", saved()
        session.key("Escape")
        session.type("Z")
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert "Z" in (book / "book.typ").read_text()
    finally:
        program.terminate()
        program.wait(5)


def open_folder(session: Session) -> None:
    """A folder in the window: its files beside the page, and all as it was the next time."""
    folder = small_book("folder-test")
    (folder / "notes").mkdir()
    (folder / "notes/ideas 10.typ").write_text("Ten")
    (folder / "notes/ideas 2.typ").write_text("Two words")
    (folder / "book.pdf").write_text("made")
    (folder / ".hidden").write_text("")
    program = session.start(folder)
    try:
        # The main file opens by itself, with the folders closed over it.
        session.picture(program, "110-folder.png")
        session.key("F6")
        session.key("Up")
        session.key("Right")  # opens the notes
        time.sleep(0.5)
        session.key("Down")
        session.picture(program, "110-notes.png")
        session.key("Return")
        time.sleep(1)
        session.key("Control_L", "Right")
        session.type(" good")
        session.picture(program, "110-unsaved.png")
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert (folder / "notes/ideas 2.typ").read_text().strip() == "Two good words"
        # A chapter opens in its book.
        session.key("F6")
        for _ in range(4):
            session.key("Up")
        session.key("Right")
        time.sleep(0.5)
        session.key("Down")
        session.key("Return")
        time.sleep(1)
        session.key("Control_L", "Down")
        session.type("Slow ")
        session.picture(program, "110-chapter.png")
        session.key("Control_L", "s")
        time.sleep(0.8)
        river = folder / "chapters/01-river.typ"
        assert "\n\nSlow Water" in river.read_text(), repr(river.read_text())
        assert program.poll() is None, "the program crashed"
        assert not [p for p in folder.rglob("*") if p.name.startswith(".") and p.name != ".hidden"]
    finally:
        program.terminate()
        program.wait(5)
    # From the last files: the same chapter, the same place, the same folders open.
    program = session.start(recover=True)
    try:
        session.hold("Alt_L", "f")
        time.sleep(0.5)
        session.key("r")
        time.sleep(0.8)
        session.picture(program, "110-recent.png")
        session.key("Return")
        time.sleep(2)
        session.type("clear ")
        session.picture(program, "110-again.png")
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert "Slow clear Water" in river.read_text(), repr(river.read_text())
        # Without the folder, the panel is what it was before.
        session.hold("Alt_L", "f")
        time.sleep(0.4)
        session.key("l")
        time.sleep(0.8)
        session.picture(program, "110-closed.png")
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def folder_names(session: Session) -> None:
    """New files, other names and the trash, in the tree of a folder."""
    folder = small_book("folder-names-test")
    (folder / "sources.bib").write_text("")
    (folder / "plan.typ").write_text('See #link("sources.bib")[the sources].')
    program = session.start(folder)
    try:
        session.key("F6")
        # Beside the main file, that is selected.
        session.hold("Shift_L", "F10")
        time.sleep(0.5)
        session.picture(program, "111-menu.png")
        session.key("n")
        time.sleep(0.6)
        session.type("plan")
        session.key("Return")
        session.picture(program, "111-taken-name.png")
        session.type(" b")
        session.key("Return")
        time.sleep(1.2)
        session.type("Words")
        session.key("Control_L", "s")
        time.sleep(0.8)
        session.picture(program, "111-new.png")
        assert (folder / "plan b.typ").read_text().strip() == "Words"
        # Another name for the file that is open: one goes on writing in it.
        session.key("F6")
        session.key("F2")
        time.sleep(0.6)
        session.type("last plan")
        session.key("Return")
        time.sleep(1)
        session.key("Escape")
        session.key("Control_L", "End")
        session.type("!")
        session.key("Control_L", "s")
        time.sleep(0.8)
        session.picture(program, "111-renamed.png")
        assert (folder / "last plan.typ").read_text().strip() == "Words!"
        assert not (folder / "plan b.typ").exists()
        # A chapter of a book that is not open: the book knows its new name.
        session.key("F6")
        session.key("Up")
        session.key("Up")
        session.key("Right")
        time.sleep(0.5)
        session.key("Down")
        session.key("F2")
        time.sleep(0.6)
        session.picture(program, "111-renaming.png")
        session.type("stream")
        session.key("Return")
        time.sleep(1)
        session.picture(program, "111-chapter.png")
        assert (folder / "chapters/stream.typ").exists()
        assert '"chapters/stream.typ"' in (folder / "book.typ").read_text()
        # What another program makes appears, and what it takes away goes.
        (folder / "chapters/99-made-outside.typ").write_text("")
        (folder / "sources.bib").unlink()
        time.sleep(1.2)
        session.picture(program, "111-outside.png")
        # To the trash, after a question.
        session.key("Delete")
        time.sleep(0.8)
        session.picture(program, "111-question.png")
        session.key("Escape")
        time.sleep(0.6)
        assert (folder / "chapters/stream.typ").exists()
        session.key("Delete")
        time.sleep(0.8)
        session.key("Return")
        time.sleep(1.2)
        session.picture(program, "111-trash.png")
        assert not (folder / "chapters/stream.typ").exists()
        trash = Path(session.env["XDG_DATA_HOME"]) / "Trash/files"
        assert (trash / "stream.typ").exists(), list(trash.glob("*"))
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def folder_surprises(session: Session) -> None:
    """Another name for a file that was left, and files taken away while they are open."""
    folder = OUT / "surprises-test"
    shutil.rmtree(folder, ignore_errors=True)
    (folder / "zone/inner").mkdir(parents=True)
    for n in range(12):
        (folder / f"zone/inner/text {n}.typ").write_text(f"Text {n}")
    (folder / "one.typ").write_text("First")
    (folder / "two.typ").write_text("Second")
    program = session.start(folder)

    def go(letters: str) -> None:
        session.key("Control_L", "Alt_L", "o")
        time.sleep(0.8)
        session.type(letters)
        time.sleep(0.3)
        session.key("Return")
        time.sleep(1)

    try:
        # The tree stays on a file that gets another name, also after it was open.
        go("one")
        session.key("End")
        go("two")
        session.key("F6")
        session.key("Up")
        for name in ['the "first"', "le café"]:
            session.key("F2")
            time.sleep(0.6)
            session.type(name)
            session.key("Return")
            time.sleep(1)
        session.picture(program, "113-renamed.png")
        assert (folder / "le café.typ").exists(), sorted(folder.iterdir())
        # The caret is where it was left.
        session.key("Return")
        time.sleep(1)
        session.type("!")
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert (folder / "le café.typ").read_text().strip() == "First!"
        # Taken away with its folder: the window says so, and does not lose the text.
        go("text 7")
        shutil.rmtree(folder / "zone")
        time.sleep(1.2)
        session.picture(program, "113-gone.png")
        go("two")
        session.picture(program, "113-question.png")
        session.key("Return")
        time.sleep(1.2)
        assert (folder / "zone/inner/text 7.typ").read_text().strip() == "Text 7"
        session.picture(program, "113-two.png")
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def folder_with_a_book(session: Session) -> None:
    """The files of the book that is open: other names, the trash, what is not saved."""
    folder = small_book("folder-book-test")
    book, chapters = folder / "book.typ", folder / "chapters"
    (folder / "alone.typ").write_text("Alone")
    program = session.start(folder)

    def save() -> str:
        session.key("Control_L", "s")
        time.sleep(0.9)
        return " ".join(re.findall(r'include "(.*?)\.typ"', book.read_text()))

    def rename(name: str) -> None:
        session.key("F2")
        time.sleep(0.6)
        session.type(name)
        session.key("Return")
        time.sleep(1.2)

    try:
        session.key("Control_L", "End")
        session.type("!")
        # The folder has files that are open: nothing is done, and the reason is said.
        session.click(110, 186, 0x111)
        session.key("r")
        time.sleep(0.6)
        session.type("parts")
        session.key("Return")
        time.sleep(0.8)
        session.picture(program, "113-refused.png")
        assert chapters.exists()
        # A chapter, with the mouse on the row and the keys after it.
        session.click(120, 246)
        time.sleep(1)
        session.key("F6")
        rename("wheel")
        session.picture(program, "113-chapter.png")
        assert (chapters / "wheel.typ").exists() and not (chapters / "02-mill.typ").exists()
        assert '"chapters/wheel.typ"' in book.read_text(), book.read_text()
        # Undo gives the old name back, on disk too.
        session.key("Escape")
        session.key("Control_L", "z")
        time.sleep(1.2)
        assert (chapters / "02-mill.typ").exists() and '"chapters/02-mill.typ"' in book.read_text()
        session.picture(program, "113-undone.png")
        # The main file: the book goes on with the other name.
        session.click(110, 306)
        time.sleep(1)
        session.key("F6")
        rename("valley")
        session.picture(program, "113-main.png")
        book = folder / "valley.typ"
        assert book.exists() and not (folder / "book.typ").exists()
        session.key("Escape")
        session.key("Control_L", "Home")
        session.type("Green ")
        assert save() == "chapters/01-river chapters/02-mill", save()
        assert "Green The Valley" in book.read_text(), repr(book.read_text())
        # A chapter goes to the trash and out of the book.
        session.click(120, 216)
        time.sleep(1)
        session.type("X")
        session.key("F6")
        session.key("Delete")
        time.sleep(0.8)
        session.picture(program, "113-question.png")
        session.key("Return")
        time.sleep(1.5)
        session.picture(program, "113-trash.png")
        assert not (chapters / "01-river.typ").exists()
        assert save() == "chapters/02-mill", save()
        assert not (chapters / "01-river.typ").exists(), "it was written again"
        # With something that is not saved, going to another document asks.
        session.key("Escape")
        session.key("Control_L", "Home")
        session.type("Very ")
        session.click(110, 246)
        time.sleep(1)
        session.picture(program, "113-unsaved.png")
        session.key("Return")
        time.sleep(1.5)
        session.picture(program, "113-alone.png")
        assert "Very Green" in book.read_text(), repr(book.read_text())
        # The file that is open goes to the trash: an empty document is left.
        session.key("F6")
        session.key("Delete")
        time.sleep(0.8)
        session.key("Return")
        time.sleep(1.5)
        session.picture(program, "113-empty.png")
        assert not (folder / "alone.typ").exists()
        session.key("Escape")
        session.type("New")
        time.sleep(0.5)
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def go_to_file(session: Session) -> None:
    """A file of the folder by some letters, and back to the one before with Enter."""
    folder = small_book("go-to-test")
    (folder / "letter.typ").write_text("Dear friend")
    program = session.start(folder)

    def go(letters: str) -> None:
        session.key("Control_L", "Alt_L", "o")
        time.sleep(1)
        session.type(letters)
        if letters:
            session.picture(program, f"112-{letters}.png")
        session.key("Return")
        time.sleep(1.2)

    try:
        go("lttr")
        session.type("My ")
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert (folder / "letter.typ").read_text().strip() == "My Dear friend"
        go("")
        session.key("Control_L", "Home")
        session.type("Green ")
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert "Green The Valley" in (folder / "book.typ").read_text()
        # Back in the letter the caret is where it was.
        go("")
        session.type("very ")
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert (folder / "letter.typ").read_text().strip() == "My very Dear friend"
        # Esc leaves it, also with letters in the field.
        session.key("Control_L", "Alt_L", "o")
        time.sleep(1)
        session.type("book")
        session.key("Escape")
        time.sleep(0.6)
        session.type("old ")
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert (folder / "letter.typ").read_text().strip() == "My very old Dear friend"
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def references_in_book(session: Session) -> None:
    """References and citations between the files of a book, and its language."""
    book = small_book("references-book-test")
    main, river, mill = (book / n for n in ("book.typ", "chapters/01-river.typ", "chapters/02-mill.typ"))
    (book / "books.bib").write_text(
        "@book{stone, author={Someone, Invented}, title={Round Stones}, date={1999}, publisher={P}}\n"
    )
    main.write_text(main.read_text() + '\n#bibliography("books.bib")\n')
    mill.write_text("= The Mill\n\ntree housse")
    folder = Path(os.environ["XDG_DATA_HOME"]) / "scrptor" / "dictionaries"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "en.aff").write_text("SET UTF-8\nTRY aeiou\n")
    (folder / "en.dic").write_text("3\nhouse\ntree\nthe\n")
    program = session.start(mill, recover=True)
    try:
        session.key("Control_L", "End")
        session.type(" see ")
        session.key("Control_L", "Alt_L", "r")
        time.sleep(1.5)
        session.picture(program, "65-places.png")
        session.type("river")
        time.sleep(0.5)
        session.key("Return")
        time.sleep(1)
        session.type(" and ")
        session.key("Control_L", "Alt_L", "c")
        time.sleep(1.5)
        session.type("round")
        time.sleep(0.5)
        session.key("Return")
        time.sleep(1)
        session.picture(program, "65-cited.png")
        session.key("Control_L", "s")
        time.sleep(1)
        text = mill.read_text()
        assert text.startswith("= The Mill\n\ntree housse see #link(<the-river>)[The River] and #cite("), text
        assert text.endswith("#cite(<stone>)"), text
        assert river.read_text().startswith("= The River <"), river.read_text()
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def panel_follows(session: Session) -> None:
    """The panel of a book shows the file being written, when it opens and afterwards."""
    book = small_book("panel-follows-test")
    names = [f"chapters/{n:02}-part.typ" for n in range(1, 31)]
    for n, name in enumerate(names, 1):
        (book / name).write_text(f"= Part {n}\n\nSome words.\n\n== Inside {n}\n\nOthers.\n")
    (book / "book.typ").write_text("The Valley\n\n" + "\n".join(f'#include "{n}"' for n in names) + "\n")

    def marked(name: str) -> list[int]:
        """The heights in the panel where there is text in the colour of the active file."""
        session.picture(program, name)
        image = GdkPixbuf.Pixbuf.new_from_file(str(OUT / name))
        data, row, size = image.get_pixels(), image.get_rowstride(), image.get_n_channels()
        found = []
        for y in range(120, image.get_height() - 90):
            line = [data[y * row + x * size:y * row + x * size + 3] for x in range(20, 200)]
            if any(p[2] > p[0] + 90 for p in line):
                found.append(y)
        return found

    program = session.start(book / names[24])
    try:
        session.key("F9")
        time.sleep(1)
        assert marked("66-panel-opened.png"), "the panel opens somewhere else"
        session.key("Control_L", "Home")
        time.sleep(1.2)
        assert marked("66-panel-first.png"), "the panel stays on the chapter of before"
        session.key("Control_L", "End")
        time.sleep(1.2)
        assert marked("66-panel-last.png"), "the panel does not go to the last chapter"
        # Whoever looks elsewhere in the panel is left there while writing goes on.
        session.key("Control_L", "Home")
        time.sleep(1.2)
        session.wheel(110, 400, 20)
        assert not marked("66-panel-away.png")
        session.type("word ")
        time.sleep(1.2)
        assert not marked("66-panel-typed.png"), "the panel moves while writing"
    finally:
        program.terminate()
        program.wait(5)


def spelling_in_book(session: Session) -> None:
    """Wrong words are underlined in all the files on the pages, whichever has the caret."""
    book = small_book("spelling-book-test")
    (book / "chapters/01-river.typ").write_text("= The tree\n\nThe housse\n")
    (book / "chapters/02-mill.typ").write_text("= The housse\n\nThe tree\n")
    main = book / "book.typ"
    main.write_text(main.read_text().replace("The Valley", "#outline(title: none)\n\nThe tree"))
    folder = Path(os.environ["XDG_DATA_HOME"]) / "scrptor" / "dictionaries"
    program = None

    def dots(name: str) -> list[int]:
        """The heights of the red dots in the page, one for each line."""
        session.picture(program, name)
        image = GdkPixbuf.Pixbuf.new_from_file(str(OUT / name))
        data, row, size = image.get_pixels(), image.get_rowstride(), image.get_n_channels()
        found = []
        for y in range(130, image.get_height() - 60):
            line = [data[y * row + x * size:y * row + x * size + 3] for x in range(200, 900)]
            if sum(p[0] > 190 and p[1] < 70 and p[2] < 70 for p in line) > 6:
                if not found or y > found[-1] + 4:
                    found.append(y)
        return found

    shutil.rmtree(folder.parent, ignore_errors=True)
    folder.mkdir(parents=True)
    (folder / "en.aff").write_text("SET UTF-8\nTRY aeiou\n")
    (folder / "en.dic").write_text("3\nhouse\ntree\nthe\n")
    program = session.start(main, recover=True)
    try:
        time.sleep(1)
        first = dots("67-from-main.png")
        # Not in the table of contents, where the heading is only a copy.
        assert len(first) == 2, first
        # A line more in the main file: they go down with their words, at once.
        session.key("Control_L", "Home")
        session.type("tree")
        session.key("Return")
        moved = dots("67-moved.png")
        assert len(moved) == 2 and moved[0] > first[0] + 8, (first, moved)
        # The right button on a word of another file corrects it there.
        session.click(330, moved[1] - 8, 0x111)
        time.sleep(1)
        session.picture(program, "67-menu.png")
        session.key("Return")
        time.sleep(1)
        assert len(dots("67-corrected.png")) == 1
        session.key("Control_L", "s")
        time.sleep(0.8)
        assert (book / "chapters/02-mill.typ").read_text() == "= The house\n\nThe tree\n"
        assert (book / "chapters/01-river.typ").read_text() == "= The tree\n\nThe housse\n"
        session.key("F7")
        assert not dots("67-off.png")
    finally:
        program.terminate()
        program.wait(5)


def long_book(name: str) -> Path:
    """An invented book of about forty pages: cover, contents, eight chapters, three bibliographies."""
    folder = OUT / name
    shutil.rmtree(folder, ignore_errors=True)
    (folder / "chapters").mkdir(parents=True)
    titles = ("Hills", "Spring", "River", "Mill", "Bridge", "Road", "Market", "Harbour")
    line = "The path number {} goes along the water for a while, then leaves it and comes back lower down. "
    for n, title in enumerate(titles, 1):
        parts = [f"= The {title} <part-{n}>", f"Here begins chapter {n}, with a grey stone at the door @b{n % 3}."]
        for section in range(1, 5):
            parts.append(f"== Walk {n}.{section}")
            parts += [(line * 5).format(*range(k, k + 5)).strip() for k in range(1, 6)]
        parts.append(f"The last words of chapter {n}, after @part-{n % 8 + 1}.")
        (folder / f"chapters/{n:02}-{title.lower()}.typ").write_text("\n\n".join(parts) + "\n")
    for n in range(3):
        (folder / f"books-{n}.bib").write_text(
            f"@book{{b{n}, author={{Someone, Invented}}, title={{Walks {n}}}, date={{190{n}}}, publisher={{P}}}}\n"
        )
    included = "\n".join(f'#include "chapters/{n:02}-{t.lower()}.typ"' for n, t in enumerate(titles, 1))
    (folder / "book.typ").write_text(
        '#set page(paper: "a5", numbering: "1")\n#set text(lang: "en")\n#set heading(numbering: "1.1")\n'
        "#show heading.where(level: 1): it => pagebreak(weak: true) + it\n\nThe Valley of the Stone\n\n#outline()\n\n"
        f'{included}\n\n#bibliography(("books-0.bib", "books-1.bib", "books-2.bib"))\n'
    )
    return folder


def whole_book(session: Session) -> None:
    """A long book from one end to the other: undo, names, order, replacing, closing."""
    book = long_book("whole-book-test")
    main = book / "book.typ"

    def read() -> dict[str, str]:
        return {p.name: p.read_text() for p in book.rglob("*.typ")}

    def save() -> dict[str, str]:
        session.key("Control_L", "s")
        time.sleep(1.2)
        return read()

    def chapter(key: str) -> None:
        session.hold("Alt_L", "d")
        session.key("c")
        time.sleep(0.4)
        session.key(key)
        time.sleep(1.2)

    before = read()
    program = session.start(main, wait=5)
    try:
        session.key("F9")
        time.sleep(1)
        # One word in the last chapter, one in the first page, then the last is renamed.
        session.key("Control_L", "End")
        session.key("Up")
        session.type("LAST ")
        session.key("Control_L", "Home")
        session.type("FIRST ")
        session.picture(program, "70-written.png")
        now = read()
        assert now == before, "written before saving"
        now = save()
        changed = sorted(name for name in now if now[name] != before[name])
        assert "book.typ" in changed and len(changed) == 2, changed
        # Everything replaced, then a chapter renamed and another moved: undone in order.
        session.key("Control_L", "h")
        time.sleep(0.5)
        session.type("stone")
        time.sleep(0.8)
        session.picture(program, "70-found.png")
        session.key("Tab")
        session.type("pebble")
        session.hold("Tab")
        session.hold("Tab")
        session.key("Return")
        time.sleep(1.5)
        session.picture(program, "70-replaced.png")
        session.key("Escape")
        replaced = save()
        want = {name: re.sub("(?i)stone", "pebble", text) for name, text in now.items()}
        assert replaced == want, [n for n in want if replaced[n] != want[n]]
        session.click(110, 156 + 38)  # the first chapter
        time.sleep(1)
        session.picture(program, "70-clicked.png")
        chapter("r")
        session.key("Control_L", "a")
        session.type("slopes")
        session.key("Return")
        time.sleep(1.5)
        session.picture(program, "70-renamed.png")
        assert "slopes.typ" in read() and "01-hills.typ" not in read()
        session.type("HERE ")
        chapter("t")
        session.picture(program, "70-taken.png")
        away = save()
        assert "slopes" not in away["book.typ"] and "slopes.typ" in away, away["book.typ"]
        assert "HERE" in away["slopes.typ"], "what was written in the file taken away is lost"
        for _ in range(12):
            session.key("Control_L", "z")
            time.sleep(0.6)
        session.picture(program, "70-undone.png")
        undone = save()
        assert undone == before, sorted(set(undone) ^ set(before))
        for _ in range(12):
            session.key("Control_L", "Shift_L", "z")
            time.sleep(0.6)
        session.picture(program, "70-redone.png")
        assert save() == away, [n for n in away if read().get(n) != away[n]]
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def book_with_faults(session: Session) -> None:
    """A chapter with an error and one that is not there: the rest is written as always."""
    book = long_book("faults-book-test")
    river, mill = book / "chapters/03-river.typ", book / "chapters/04-mill.typ"
    river.write_text(river.read_text().replace("The last words", "#nothing(1)\n\nThe last words"))
    mill.unlink()
    program = session.start(book / "chapters/02-spring.typ", wait=5)
    try:
        session.key("F9")
        time.sleep(1)
        session.picture(program, "71-opened.png")
        session.key("Control_L", "Home")
        session.type("FIRST ")
        session.key("Control_L", "s")
        time.sleep(1)
        assert "FIRST The Valley" in (book / "book.typ").read_text()
        session.key("Control_L", "Shift_L", "e")
        time.sleep(1.5)
        session.key("Control_L", "a")
        session.type(str(book / "faults.pdf"))
        session.key("Return")
        time.sleep(3)
        session.picture(program, "71-export.png")
        assert not (book / "faults.pdf").exists()
        session.key("Escape")
        session.key("Escape")
        time.sleep(0.5)
        # The missing chapter comes back, from another program, and the error is taken away.
        mill.write_text("= The Mill <part-4>\n\nBack again.\n")
        river.write_text(river.read_text().replace("#nothing(1)\n\n", ""))
        session.key("Control_L", "n")
        time.sleep(2)
        session.key("Control_L", "w")
        time.sleep(2)
        session.type("X")
        time.sleep(1.5)
        session.picture(program, "71-mended.png")
        session.key("Control_L", "Shift_L", "e")
        time.sleep(1.5)
        session.key("Control_L", "a")
        session.type(str(book / "mended.pdf"))
        session.key("Return")
        time.sleep(4)
        assert (book / "mended.pdf").exists(), "the PDF is not made after the faults are gone"
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def copy_of_a_book(session: Session) -> None:
    """Save As of the main file: in its folder the book goes on there, elsewhere it is a copy."""
    book = small_book("copy-book-test")
    main, mill = book / "book.typ", book / "chapters/02-mill.typ"
    (book / "elsewhere").mkdir()
    program = session.start(main)

    def save_as(path: Path) -> None:
        session.key("Control_L", "Shift_L", "s")
        time.sleep(1.5)
        session.key("Control_L", "a")
        session.type(str(path))
        session.key("Return")
        time.sleep(2.5)

    try:
        session.key("Control_L", "End")
        session.type(" End")
        session.key("Control_L", "Home")
        session.type("A ")
        save_as(book / "elsewhere/copy.typ")
        session.picture(program, "72-elsewhere.png")
        assert "A The Valley" in (book / "elsewhere/copy.typ").read_text()
        session.type("B ")
        session.key("Control_L", "s")
        time.sleep(1)
        assert "A B The Valley" in main.read_text(), "the book went away without its chapters"
        assert "B " not in (book / "elsewhere/copy.typ").read_text()
        assert mill.read_text().endswith("water. End\n"), mill.read_text()
        save_as(book / "second.typ")
        session.type("C ")
        session.key("Control_L", "End")
        session.type(" More")
        session.key("Control_L", "s")
        time.sleep(1)
        assert "A B C The Valley" in (book / "second.typ").read_text()
        assert "C " not in main.read_text()
        assert mill.read_text().endswith("water. End More\n"), mill.read_text()
    finally:
        program.terminate()
        program.wait(5)


def export_of_a_chapter(session: Session) -> None:
    """The PDF of the book, and that of the pages of one file."""
    book = small_book("export-book-test")
    main = book / "book.typ"
    main.write_text(main.read_text().replace("#include", "#pagebreak()\n#include"))
    program = session.start(book / "chapters/02-mill.typ")

    def pages(name: str) -> int:
        time.sleep(1.5)
        session.key("Control_L", "a")
        session.type(str(book / name))
        time.sleep(0.5)
        session.key("Return")
        time.sleep(2)
        about = subprocess.run(["pdfinfo", book / name], capture_output=True, text=True, check=True)
        return int(re.search(r"Pages:\s+(\d+)", about.stdout)[1])

    try:
        session.key("Control_L", "Shift_L", "e")
        assert pages("all.pdf") == 3
        session.hold("Alt_L", "f")
        time.sleep(0.5)
        session.key("f")
        assert pages("mill.pdf") == 1
    finally:
        program.terminate()
        program.wait(5)


def search_in_book(session: Session) -> None:
    """Search and replace through the files, and the settings from a chapter."""
    book = small_book("search-book-test")
    names = ("book.typ", "chapters/01-river.typ", "chapters/02-mill.typ")
    before = [(book / name).read_text() for name in names]
    program = session.start(book / "book.typ")
    try:
        session.key("Control_L", "h")
        time.sleep(0.5)
        session.type("the")
        time.sleep(0.8)
        for _ in range(3):
            session.key("Return")
            time.sleep(0.2)
        session.picture(program, "63-found.png")
        session.key("Tab")
        session.type("a")
        session.hold("Tab")
        session.hold("Tab")
        session.key("Return")
        time.sleep(1)
        session.picture(program, "63-replaced.png")
        session.key("Escape")
        session.key("Control_L", "s")
        time.sleep(1)
        after = [(book / name).read_text() for name in names]
        assert after == [re.sub("(?i)the", "a", text) for text in before], after
        session.key("Control_L", "z")
        time.sleep(0.5)
        session.key("Control_L", "s")
        time.sleep(1)
        assert [(book / name).read_text() for name in names] == before
        # Settings with the caret in a chapter.
        session.key("Control_L", "End")
        session.key("Control_L", "Shift_L", "p")
        time.sleep(1)
        session.picture(program, "63-settings.png")
        session.key("space")
        time.sleep(0.5)
        session.key("Down")
        session.key("Return")
        time.sleep(0.8)
        session.key("Escape")
        time.sleep(0.5)
        session.key("Control_L", "s")
        time.sleep(1)
        now = [(book / name).read_text() for name in names]
        assert now[1:] == before[1:] and now[0] != before[0], now
        session.key("Control_L", "z")
        session.key("Control_L", "s")
        time.sleep(1)
        assert [(book / name).read_text() for name in names] == before
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def caret_seen(session: Session, program, top: int = 225, bottom: int = 255) -> bool:
    """Looks for dark pixels at the left margin; more pictures, because it blinks."""
    for attempt in range(8):
        session.picture(program, "8-empty-paragraph.png")
        image = GdkPixbuf.Pixbuf.new_from_file(str(OUT / "8-empty-paragraph.png"))
        pixels, stride, step = image.get_pixels(), image.get_rowstride(), image.get_n_channels()
        dark = sum(pixels[y * stride + x * step] < 90 for y in range(top, bottom) for x in range(244, 252))
        if dark >= 10:
            return True
        # Uneven pauses: even ones can keep the pace of the blinking.
        time.sleep(0.13 * attempt)
    return False


def formula_seen(session: Session) -> None:
    """The code of a formula is in the panel as soon as it opens."""
    document = OUT / "formula-seen.typ"
    document.write_text("Some text ")
    program = session.start(document)
    try:
        session.key("Control_L", "End")
        session.key("Control_L", "Alt_L", "m")
        time.sleep(1)
        session.picture(program, "47-formula-seen.png")
        shot = GdkPixbuf.Pixbuf.new_from_file(str(OUT / "47-formula-seen.png"))
        pixels, row, step = shot.get_pixels(), shot.get_rowstride(), shot.get_n_channels()
        # The sign of the formula is orange, in the first line of the box.
        points = (pixels[y * row + x * step:][:3] for y in range(300, 420) for x in range(780, 1090))
        assert any(r > 150 and 60 < g < 140 and b < 70 for r, g, b in points), "the panel is blank"
    finally:
        program.terminate()
        program.wait(5)


def new_document(session: Session) -> None:
    """The caret is visible where there is no text yet."""
    program = session.start()
    try:
        session.picture(program, "7-new.png")
        assert caret_seen(session, program, top=190, bottom=225), "no caret in a new document"
        session.type("List")
        session.key("Return")
        assert caret_seen(session, program), "no caret in the empty paragraph"
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def documentation_pictures(session: Session) -> None:
    """The pictures of README and manual: copy them to docs/images when the window changes."""
    # The title shows the folder: a neutral one.
    home = OUT / "home"
    folder = home / "Documents"
    folder.mkdir(parents=True, exist_ok=True)
    images = Path(__file__).parents[2] / "docs/images"
    before = dict(session.env)

    # The template for a book, as if somebody had begun to write in its folder.
    book = folder / "walks"
    shutil.rmtree(book, ignore_errors=True)
    shutil.copytree(Path(__file__).parents[2] / "templates/en/book", book)
    for name, text in [("notes/to do.typ", "Ask about the bridge."), ("notes/places.typ", "The mill.")]:
        (book / name).parent.mkdir(exist_ok=True)
        (book / name).write_text(text)

    def picture(name: str, source: str, keys: list, dark: bool = False) -> None:
        document = folder / source
        if document != book:
            document = document.with_suffix(".typ")
            shutil.copy(images / document.name, document)
        session.env["HOME"] = str(home)
        if dark:
            session.env["ADW_DEBUG_COLOR_SCHEME"] = "prefer-dark"
        program = session.start(document)
        session.env.clear()
        session.env.update(before)
        try:
            time.sleep(0.5)
            for key in keys:
                if isinstance(key, str):
                    session.type(key)
                elif isinstance(key[0], int):
                    session.click(*key)
                else:
                    session.key(*key)
                time.sleep(0.5)
            time.sleep(1)
            session.picture(program, f"docs-{name}.png")
        finally:
            program.terminate()
            program.wait(5)

    panel = ("Control_L", "Shift_L", "k")
    picture("window", "path", [("F9",)])
    picture("dark", "path", [("F9",)], dark=True)
    picture("code", "path", [panel, (150, 420)])
    picture("table", "path", [("Control_L", "End"), ("Return",), (895, 63), ("Down",)])
    picture("settings", "path", [("Control_L", "Shift_L", "p")])
    picture("templates", "path", [("Control_L", "Shift_L", "t")])
    picture("cover", "cover", [("F9",)])
    picture("folder", "walks", [("F6",), ("Up",), ("Right",), (112, 739), (106, 625)])
    picture("formula", "path", [("Control_L", "End"), ("Return",), ("Control_L", "Alt_L", "m"), "x^2 + y^2"])


RANDOM_KEYS = [
    "Left", "Right", "Up", "Down", "Home", "End", "Return", "Return", "BackSpace", "BackSpace",
    "Delete", "Tab", "Shift_L Tab", "Prior", "Next", "Shift_L Return", "Shift_L Left",
    "Shift_L Right", "Shift_L Down", "Shift_L Up", "Shift_L End", "Control_L Shift_L Left",
    "Control_L Home", "Control_L End", "Control_L Left", "Control_L Right", "Control_L Up",
    "Control_L Down", "Control_L b", "Control_L i", "Control_L u", "Control_L z", "Control_L z",
    "Control_L y", "Control_L c", "Control_L x", "Control_L v", "Control_L Shift_L v",
    "Control_L a", "Control_L d", "Control_L e", "Control_L l", "Control_L r", "Control_L j",
    "Control_L Alt_L 1", "Control_L Alt_L 2", "Control_L Alt_L 0", "Control_L Alt_L m",
    "Control_L k", "Control_L f", "Control_L h", "Control_L g", "Control_L Return",
    "Control_L Shift_L k", "Control_L Shift_L p", "F9", "F9", "F11", "Escape", "Escape", "Escape",
    "Menu", "Alt_L Up", "Alt_L Down", "Control_L plus", "Control_L minus", "Control_L 0",
    "Control_L s", "F3", "Control_L Shift_L BackSpace", "Control_L BackSpace", "Control_L Delete",
]
RANDOM_WORDS = ["stone ", "a", "= ", "- ", "+ ", "$x$", "*b*", "_c_", "`d`", "\\", "#", "[", "]", '"', "1. ", "<x>", "@t"]
RANDOM_START = """#set page(paper: "a4", numbering: "1")
#set text(lang: "en")

#outline()

= One

Some *bold* and _slanted_ words#footnote[A note.] with $a^2$ and `raw`.

- one
  - inner
- two

#figure(table(
  columns: (1fr, 1fr),
  table.header([A], [B]),
  [c], [d],
), caption: [Cap]) <t>

See @t for it.

#quote(block: true)[Said.]

```rust
fn a() {}
```

$ x + y $

#columns(2)[left words

more words]

= Two

Last words here.
"""


def at_random(session: Session) -> None:
    """Keys, clicks and buttons at random: the program must not close. Only runs by name,
    for RANDOM_SECONDS from RANDOM_SEED."""
    seed = int(os.environ.get("RANDOM_SEED", "1"))
    end = time.time() + float(os.environ.get("RANDOM_SECONDS", "60"))
    chance = random.Random(seed)
    # What is written by mistake in a file window stays here.
    home = OUT / "home"
    home.mkdir(exist_ok=True)
    session.env["HOME"] = str(home)
    document = OUT / "random.typ"
    document.write_text(RANDOM_START)
    program = session.start(document)
    done: list[str] = []

    def alive() -> None:
        assert program.poll() is None, f"seed {seed}, the program closed after {done[-30:]}"

    try:
        while time.time() < end:
            for _ in range(60):
                what = chance.random()
                if what < 0.25:
                    done.append(chance.choice(RANDOM_WORDS))
                    session.type(done[-1])
                elif what < 0.9:
                    done.append(chance.choice(RANDOM_KEYS))
                    session.key(*done[-1].split())
                elif what < 0.97:
                    x, y = chance.randint(100, 1000), chance.randint(110, 950)
                    button = chance.choice([0x110] * 4 + [0x111])
                    done.append(f"click {x},{y} {button:x}")
                    session.click(x, y, button)
                else:  # the buttons from bold to link: the next opens a file window
                    x = chance.randint(330, 840)
                    done.append(f"button at {x}")
                    session.click(x, 63)
                alive()
            for _ in range(4):
                session.key("Escape")
                time.sleep(0.1)
            session.picture(program, "random.png")
            alive()
        print(f"{len(done)} actions")
    finally:
        program.kill()
        program.wait(5)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    session = Session()
    try:
        chosen = sys.argv[2:]
        for test in (basics, menus_and_selection, lists, settings, find, export, recovery, copy_on_leaving, no_safety_copy, mouse_and_accents, files, changed_outside, same_file_twice, code_panel, formula_seen, refused_code, code_follows, covers, across, menu_on_a_selection, squares, bottom_bar, above_the_contents, a_whole_document, help_menu, recent_files, narrow_window, narrow_menus, dark_theme, notes_and_blocks, tables, included, book_files, which_book, chapters, chapters_by_keys, open_folder, folder_names, folder_surprises, folder_with_a_book, go_to_file, references_in_book, panel_follows, spelling_in_book, whole_book, book_with_faults, copy_of_a_book, export_of_a_chapter, search_in_book, spelling, outline, looks, sizes, under_a_table, writing, between_programs, from_other_programs, raw_text, letters, templates, new_book, columns_of_a_table, grey_commands, sorting, margin, mouse_gestures, selecting_code, columns_by_mouse, sections, whole_screen, typing_after_commands, packages, windows_by_keys, references, save_first, link_to_a_file, images, links, fields, italian, long_document, memory, new_document, documentation_pictures, accessible.menu_by_keys, accessible.image_by_keys, accessible.outline_by_keys, accessible.find_by_keys, accessible.bars_by_keys, accessible.high_contrast, accessible.screen_reader, at_random):
            if test.__name__ not in chosen if chosen else test is at_random:
                continue
            test(session)
            print(f"{test.__name__}: ok")
    finally:
        session.mutter.terminate()
        session.mutter.wait(5)


main()
