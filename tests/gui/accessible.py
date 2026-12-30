"""Tests of the program used without a mouse.

They are run by drive.py, like the others.
"""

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
        session.key("Escape")
        time.sleep(0.4)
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
