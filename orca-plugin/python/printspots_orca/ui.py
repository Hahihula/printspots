"""Assemble the page from its files. OrcaSlicer takes one self-contained HTML string.

Plain `open` on paths next to this module, not `importlib.resources`: this runs when the window
opens, on a worker thread, and the first use of `importlib.resources` imports modules whose .pyc
cache writes OrcaSlicer blocks there, each with a permission dialog that freezes the window.
"""
import os

UI_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "ui")


def _read(name):
    with open(os.path.join(UI_DIR, name), encoding="utf-8") as file:
        return file.read()


def load_page():
    return _read("index.html").replace("/*STYLE*/", _read("style.css")).replace("/*SCRIPT*/", _read("app.js"))
