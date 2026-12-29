"""Drives the real program in an isolated, invisible GNOME session.

Usage: tests/gui/prova.sh OUTPUT_FOLDER (it prepares the isolated session).
Needs mutter and PyGObject. The debug build must exist.
"""

import os
import subprocess
import sys
import time
from pathlib import Path

import gi

gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, GdkPixbuf, Gio, GLib  # noqa: E402

PROGRAM = Path(__file__).parents[2] / "target/debug/editor-typ"
OUT = Path(sys.argv[1])
START = '#set page(paper: "a4")\n#set text(lang: "it")\n\n= Prova\n\nPrimo paragrafo.\n\n#outline()\n'


class Session:
    def __init__(self) -> None:
        self.env = os.environ | {
            "WAYLAND_DISPLAY": "prova-0",
            "GSETTINGS_BACKEND": "memory",
            "GDK_BACKEND": "wayland",
            "EDITOR_TYP_ISTANTANEA": str(OUT / "finestra.png"),
        }
        self.mutter = subprocess.Popen(
            ["mutter", "--headless", "--wayland", "--no-x11", "--wayland-display", "prova-0",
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

    def key(self, *names: str) -> None:
        values = [Gdk.keyval_from_name(n) for n in names]
        for v in values:
            self.remote("NotifyKeyboardKeysym", GLib.Variant("(ub)", (v, True)))
        for v in reversed(values):
            self.remote("NotifyKeyboardKeysym", GLib.Variant("(ub)", (v, False)))
        time.sleep(0.02)

    def type(self, text: str) -> None:
        for ch in text:
            self.key(Gdk.keyval_name(Gdk.unicode_to_keyval(ord(ch))))

    def click(self, x: float, y: float, button: int = 0x110) -> None:
        for dx, dy in [(-5000, -5000), (x, y)]:
            self.remote("NotifyPointerMotionRelative", GLib.Variant("(dd)", (dx, dy)))
            time.sleep(0.1)
        for down in (True, False):
            self.remote("NotifyPointerButton", GLib.Variant("(ib)", (button, down)))
        time.sleep(0.4)

    def picture(self, program, name: str) -> None:
        time.sleep(0.4)
        shot = OUT / "finestra.png"
        shot.unlink(missing_ok=True)
        (OUT / "finestra.richiesta").touch()
        for _ in range(50):
            time.sleep(0.1)
            if shot.exists():
                time.sleep(0.3)
                shot.rename(OUT / name)
                return
        raise SystemExit("no picture")


def basics(session: Session) -> None:
    """Typing, bold, italics, clicking and saving."""
    document = OUT / "documento.typ"
    document.write_text(START)
    program = subprocess.Popen([PROGRAM, document], env=session.env)
    try:
        time.sleep(4)
        session.picture(program, "1-aperto.png")
        session.key("Control_L", "Home")
        session.key("Down")
        session.key("End")
        session.type(" Perché #1 costa 5$, ")
        session.key("Control_L", "b")
        session.type("molto")
        session.key("Control_L", "b")
        session.type(" davvero.")
        session.key("Return")
        session.picture(program, "2-scritto.png")
        session.type("Altro testo")
        session.key("Shift_L", "Control_L", "Left")
        session.key("Control_L", "i")
        session.picture(program, "3-corsivo.png")
        session.key("Control_L", "s")
        time.sleep(0.5)
        expected = START.replace(
            "Primo paragrafo.",
            "Primo paragrafo. Perché \\#1 costa 5\\$, *molto* davvero.\n\nAltro _testo_",
        )
        assert document.read_text() == expected, "unexpected text"
        session.key("Control_L", "Home")
        session.click(300, 366)
        session.type("X")
        session.picture(program, "4-clic.png")
        session.key("Control_L", "s")
        time.sleep(0.5)
        assert "= ProvaX" in document.read_text(), "the click missed the title"
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def long_document(session: Session) -> None:
    """Fast typing on about 90 pages: slow layouts must not lose characters."""
    paragraph = "sentiero lungo la montagna verso sera " * 18
    start = '#set page(paper: "a4")\n\nInizio.\n\n' + f"{paragraph.strip()}.\n\n" * 500
    document = OUT / "lungo.typ"
    document.write_text(start)
    program = subprocess.Popen([PROGRAM, document], env=session.env)
    try:
        time.sleep(6)
        session.key("Control_L", "Home")
        session.key("End")
        typed = " Questo testo viene scritto molto in fretta, senza aspettare la pagina."
        session.type(typed)
        session.key("Control_L", "s")
        time.sleep(1.5)
        assert document.read_text() == start.replace("Inizio.", "Inizio." + typed, 1), "lost text"
        session.key("Control_L", "End")
        time.sleep(1)
        session.type(" Fine")
        session.picture(program, "5-lungo.png")
        # Unsaved changes: closing must ask, not quit.
        session.key("Control_L", "w")
        time.sleep(0.7)
        assert program.poll() is None, "closed without asking"
        session.picture(program, "6-chiusura.png")
    finally:
        program.terminate()
        program.wait(5)


def highlight_centre(session: Session, program) -> tuple[float, float]:
    """The middle of the first line of selected text (light blue pixels)."""
    session.picture(program, "9-selezione.png")
    image = GdkPixbuf.Pixbuf.new_from_file(str(OUT / "9-selezione.png"))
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
    document = OUT / "colonne.typ"
    document.write_text("#columns(2)[\n  Prima parola qui.\n\n  Seconda riga.\n]\n")
    program = subprocess.Popen([PROGRAM, document], env=session.env)

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        time.sleep(3)
        session.key("Control_L", "Home")
        session.key("Shift_L", "Control_L", "Right")
        session.key("Delete")
        assert "[\n  parola qui." in saved() or "[\n   parola qui." in saved(), saved()
        session.key("Control_L", "z")
        session.key("Control_L", "Home")
        session.key("Shift_L", "Control_L", "Right")
        session.key("BackSpace")
        assert "Prima" not in saved(), saved()
        session.key("Control_L", "z")
        assert "Prima parola qui." in saved(), saved()

        # Title from the keyboard, then back to normal text.
        session.key("Control_L", "Home")
        session.key("Control_L", "Alt_L", "2")
        assert "  == Prima parola qui." in saved(), saved()
        session.picture(program, "10-titolo.png")
        session.key("Control_L", "Alt_L", "0")
        assert "==" not in saved(), saved()

        # Copy and paste.
        session.key("Shift_L", "End")
        session.key("Control_L", "c")
        session.key("Control_L", "End")
        session.key("Control_L", "v")
        time.sleep(0.4)
        assert saved().count("Prima parola qui.") == 2, saved()

        # Right button on the selection: the first entry is "Taglia".
        session.key("Control_L", "Home")
        session.key("Shift_L", "End")
        x, y = highlight_centre(session, program)
        session.click(x, y, 0x111)
        session.key("Home")
        session.key("Return")
        time.sleep(0.4)
        text = saved()
        assert text.count("Prima parola qui.") == 1, text
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def caret_seen(session: Session, program, top: int = 251, bottom: int = 281) -> bool:
    """Looks for dark pixels at the left margin; more pictures, because it blinks."""
    for _ in range(5):
        session.picture(program, "8-paragrafo-vuoto.png")
        image = GdkPixbuf.Pixbuf.new_from_file(str(OUT / "8-paragrafo-vuoto.png"))
        pixels, stride, step = image.get_pixels(), image.get_rowstride(), image.get_n_channels()
        dark = sum(pixels[y * stride + x * step] < 90 for y in range(top, bottom) for x in range(244, 252))
        if dark >= 10:
            return True
        time.sleep(0.25)
    return False


def new_document(session: Session) -> None:
    """The caret is visible where there is no text yet."""
    program = subprocess.Popen([PROGRAM], env=session.env)
    try:
        time.sleep(3)
        # The simulated keyboard, and so the focus, only exists after the first key.
        session.key("Shift_L")
        session.picture(program, "7-nuovo.png")
        assert caret_seen(session, program, top=216, bottom=251), "no caret in a new document"
        session.type("Elenco")
        session.key("Return")
        assert caret_seen(session, program), "no caret in the empty paragraph"
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    session = Session()
    try:
        chosen = sys.argv[2:]
        for test in (basics, menus_and_selection, long_document, new_document):
            if chosen and test.__name__ not in chosen:
                continue
            test(session)
            print(f"{test.__name__}: ok")
    finally:
        session.mutter.terminate()
        session.mutter.wait(5)


main()
