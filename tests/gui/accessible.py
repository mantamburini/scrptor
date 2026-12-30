"""Tests of the program used without a mouse, and of what a screen reader gets.

They are run by drive.py, like the others.
"""

import subprocess
import sys
import time
from contextlib import contextmanager
from pathlib import Path

from gi.repository import GdkPixbuf

OUT = Path(sys.argv[1])


@contextmanager
def opened(session, name: str, text: str, **environment: str):
    """The program with a new document, and a function that saves and reads it."""
    document = OUT / name
    document.write_text(text)
    session.env.update(environment)
    try:
        program = session.start(document)
    finally:
        for key in environment:
            del session.env[key]

    def saved() -> str:
        session.key("Control_L", "s")
        time.sleep(0.6)
        return document.read_text()

    try:
        yield program, saved
        assert program.poll() is None, "the program crashed"
    finally:
        program.terminate()
        program.wait(5)


def menu_by_keys(session) -> None:
    """The menu of the right button from the keyboard keeps the selection."""
    with opened(session, "menu-keys.typ", "First words.\n\nSecond words.\n") as (program, saved):
        session.key("Control_L", "Home")
        # The caret ends in the next paragraph, where nothing is highlighted.
        session.key("Shift_L", "Control_L", "Down")
        session.hold("Shift_L", "F10")
        time.sleep(0.6)
        session.picture(program, "90-menu-by-keys.png")
        session.key("Home")
        session.key("Return")
        time.sleep(0.6)
        assert "First" not in saved(), repr(saved())


def image_by_keys(session) -> None:
    """An image selected with the arrows takes another width."""
    (OUT / "box.svg").write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
        '<rect width="200" height="100" fill="#c33"/></svg>'
    )
    text = 'Before\n\n#image("box.svg", width: 50%)\n\nAfter\n'
    with opened(session, "image-keys.typ", text) as (program, saved):
        session.key("Control_L", "Home")
        session.key("End")
        # From the end of a paragraph to the start of the next one, past the image.
        session.key("Shift_L", "Right")
        time.sleep(0.4)
        session.picture(program, "91-image-by-keys.png")
        session.key("Control_L", "Alt_L", "i")
        time.sleep(1)
        session.picture(program, "92-image-width-by-keys.png")
        session.key("Control_L", "a")
        session.type("30")
        session.key("Return")
        time.sleep(0.8)
        assert "width: 30%" in saved(), repr(saved())


def outline_by_keys(session) -> None:
    """Sections are reached and moved from the outline, with its keys and its menu."""
    text = "= One\n\nfirst\n\n= Two\n\nsecond\n\n= Three\n\nthird\n"
    with opened(session, "outline-keys.typ", text) as (program, saved):

        def order() -> str:
            return " ".join(line[2:] for line in saved().splitlines() if line.startswith("="))

        session.key("Control_L", "Home")
        session.key("F9")
        time.sleep(0.8)
        session.key("F6")
        time.sleep(0.3)
        session.key("Down")
        time.sleep(0.6)
        session.picture(program, "93-outline-by-keys.png")
        session.hold("Alt_L", "Page_Down")
        time.sleep(1)
        assert order() == "One Three Two", order()
        # The list was made again, and still has the keyboard.
        session.key("Up")
        time.sleep(0.6)
        session.hold("Shift_L", "F10")
        time.sleep(0.6)
        session.picture(program, "94-outline-menu-by-keys.png")
        session.key("Home")
        session.key("Return")
        time.sleep(1)
        assert order() == "Three One Two", order()
        session.key("Escape")
        session.type("X")
        time.sleep(0.4)
        assert "= XThree" in saved(), repr(saved())


def find_by_keys(session) -> None:
    """While replacing, the choices of the search are reached with Alt."""
    with opened(session, "find-keys.typ", "two Two twofold\n") as (program, saved):
        session.key("Control_L", "h")
        time.sleep(0.5)
        session.type("two")
        session.hold("Alt_L", "c")
        session.hold("Alt_L", "w")
        time.sleep(0.4)
        session.picture(program, "95-find-by-keys.png")
        session.key("Tab")
        session.type("2")
        # Past the first button, to the one for all.
        session.key("Tab")
        session.key("Tab")
        session.key("space")
        time.sleep(0.6)
        session.key("Escape")
        assert saved() == "2 Two twofold\n", repr(saved())


def bars_by_keys(session) -> None:
    """Out of the page and back; the menus in full screen."""
    with opened(session, "bars-keys.typ", "Some words here.\n") as (program, saved):
        session.click(1000, 800)
        session.key("Control_L", "Home")
        # From the page to the bar at the bottom, or to those above.
        session.key("Control_L", "Tab")
        time.sleep(0.3)
        session.picture(program, "96-out-of-the-page.png")
        session.key("Escape")
        session.type("A")
        assert saved().startswith("ASome"), repr(saved())
        session.key("F11")
        time.sleep(1)
        session.key("F10")
        time.sleep(0.8)
        session.picture(program, "97-full-screen-menus.png")

        def menus_shown(name: str) -> bool:
            """Whether the top of the window is a white bar, and not the grey desk."""
            image = GdkPixbuf.Pixbuf.new_from_file(str(OUT / name))
            return image.get_pixels()[12 * image.get_rowstride() + 800 * image.get_n_channels()] > 245

        assert menus_shown("97-full-screen-menus.png")
        # The second menu is Edit, and its first command Undo.
        session.key("Right")
        time.sleep(0.4)
        session.key("Home")
        session.key("Return")
        time.sleep(0.6)
        assert saved().startswith("Some"), repr(saved())
        session.key("Control_L", "Shift_L", "z")
        session.key("F10")
        time.sleep(0.5)
        session.key("Escape")
        time.sleep(0.6)
        session.picture(program, "98-full-screen-page.png")
        assert not menus_shown("98-full-screen-page.png")
        session.key("Escape")
        time.sleep(0.6)
        session.type("B")
        time.sleep(0.4)
        session.picture(program, "98-full-screen-again.png")
        assert saved().startswith("ABSome"), repr(saved())


def high_contrast(session) -> None:
    """Light and dark with more contrast: the panels have an edge, the selection is darker."""
    text = "= Title\n\nSome wrongg words, and #strong[others].\n"
    for scheme in ("prefer-light", "prefer-dark"):
        environment = {"ADW_DEBUG_HIGH_CONTRAST": "1", "ADW_DEBUG_COLOR_SCHEME": scheme}
        with opened(session, "contrast.typ", text, **environment) as (program, _):
            session.key("F9")
            session.key("Control_L", "Home")
            session.key("Shift_L", "Down")
            time.sleep(0.8)
            name = f"99-contrast-{scheme}.png"
            session.picture(program, name)
            image = GdkPixbuf.Pixbuf.new_from_file(str(OUT / name))
            data, stride, step = image.get_pixels(), image.get_rowstride(), image.get_n_channels()
            edge, inside = data[600 * stride], data[600 * stride + 10 * step]
            assert abs(edge - inside) > 100, (scheme, edge, inside)
            # On the white page; the paler blue of every day has more red.
            row = data[205 * stride : 205 * stride + 700 * step]
            reds = [row[i] for i in range(270 * step, len(row), step) if row[i + 2] > 230]
            assert min(reds) < 165, (scheme, min(reds))


# The bus of the screen readers, and who keeps the list of the programs on it. systemd,
# which would start the second, is not in the hidden session.
SERVICES = (["/usr/lib/at-spi-bus-launcher", "--launch-immediately"], ["/usr/lib/at-spi2-registryd"])


class Reader:
    """A small screen reader: it finds the page and writes down what it is told."""

    def __init__(self) -> None:
        import gi

        gi.require_version("Atspi", "2.0")
        from gi.repository import Atspi, GLib

        self.atspi, self.context = Atspi, GLib.MainContext.default()
        self.heard: list[tuple[str, object]] = []
        self.listener = Atspi.EventListener.new(lambda event: self.heard.append((event.type, event.any_data)))
        for kind in ("announcement", "text-changed", "text-caret-moved", "text-selection-changed"):
            self.listener.register(f"object:{kind}")

    def wait(self, seconds: float = 0.6) -> None:
        end = time.time() + seconds
        while time.time() < end:
            self.context.iteration(False)
            time.sleep(0.005)

    def all(self) -> list:
        """The parts of the program that are open."""
        found = []
        desktop = self.atspi.get_desktop(0)
        waiting = [desktop.get_child_at_index(i) for i in range(desktop.get_child_count())]
        while waiting:
            part = waiting.pop()
            if part is None:
                continue
            found.append(part)
            waiting.extend(part.get_child_at_index(i) for i in range(part.get_child_count()))
        return found

    def told(self, kind: str) -> list:
        """What was said of a kind since the last time."""
        self.wait()
        told = [data for name, data in self.heard if name.startswith(f"object:{kind}")]
        self.heard.clear()
        return told


@contextmanager
def accessibility_bus():
    """The bus of the screen readers in the hidden session; false if it does not start."""
    if not all(Path(command[0]).exists() for command in SERVICES):
        yield False
        return
    started = []
    try:
        for command in SERVICES:
            started.append(subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
            time.sleep(1)
        yield all(service.poll() is None for service in started)
    finally:
        for service in reversed(started):
            service.terminate()
            service.wait(5)


def screen_reader(session) -> None:
    """The page is read as a text field, and the messages are said."""
    with accessibility_bus() as bus:
        reader = None
        if bus:
            try:
                reader = Reader()
                reader.atspi.get_desktop(0).get_child_count()
            except Exception as error:  # noqa: BLE001 - whatever is missing on this system
                print(f"the accessibility bus does not answer: {error}")
                reader = None
        if reader is None:
            print("screen_reader: skipped, there is no accessibility bus")
            return
        text = "= Title\n\nFirst *bold* words.\n\nSecond \\#1.\n"
        with opened(session, "reader.typ", text, GTK_A11Y="atspi") as (program, _):
            session.key("Control_L", "Home")
            session.key("F9")
            session.key("Control_L", "Shift_L", "k")
            session.key("Escape")
            reader.wait(1)
            parts = reader.all()
            role = reader.atspi.Role.TEXT
            named = [p for p in parts if p.get_role() == role and p.get_name() == "Page of the document"]
            assert named, [(p.get_role_name(), p.get_name()) for p in parts]
            states = named[0].get_state_set()
            for state in ("EDITABLE", "MULTI_LINE", "FOCUSED"):
                assert states.contains(getattr(reader.atspi.StateType, state)), state
            page = named[0].get_text_iface()
            assert page, "the page has no text"
            read = reader.atspi.Text
            whole = read.get_text(page, 0, -1)
            assert whole == "Title\nFirst bold words.\nSecond #1.", repr(whole)
            assert read.get_character_count(page) == len(whole)

            # The caret, the line and the word where it is.
            session.key("Down")
            reader.wait()
            place = read.get_caret_offset(page)
            assert 6 <= place < 24, place
            line = read.get_string_at_offset(page, place, reader.atspi.TextGranularity.LINE)
            assert line.content.strip() == "First bold words.", repr(line.content)
            session.key("Home")
            reader.wait()
            place = read.get_caret_offset(page)
            word = read.get_string_at_offset(page, place, reader.atspi.TextGranularity.WORD)
            assert word.content == "First ", repr(word.content)

            # What is typed and deleted, and what is selected.
            reader.told("")
            session.type("X")
            assert reader.told("text-changed:insert") == ["X"]
            session.key("BackSpace")
            assert reader.told("text-changed:delete") == ["X"]
            session.key("Shift_L", "Control_L", "Right")
            assert reader.told("text-selection-changed")
            chosen = read.get_selection(page, 0)
            assert whole[chosen.start_offset : chosen.end_offset].strip() == "First", chosen.start_offset

            # A refusal is said, also twice.
            session.key("Right")
            for _ in range(2):
                session.hold("Alt_L", "i")
                time.sleep(0.4)
                session.key("u")
                assert "There are no columns here: choose how many in Format > Columns." in reader.told("announcement")
                session.key("Right")

            # Whatever takes the keyboard has a name; not what only holds other things.
            parts = reader.all()
            focusable = reader.atspi.StateType.FOCUSABLE
            nameless = {p.get_role_name() for p in parts if p.get_state_set().contains(focusable) and not p.get_name()}
            assert nameless <= {"scroll pane", "panel"}, nameless
            rows = [p.get_name() for p in parts if p.get_role() == reader.atspi.Role.LIST_ITEM]
            assert "Title" in rows, rows
