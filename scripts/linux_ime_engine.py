#!/usr/bin/env python3
"""Deterministic IBus engine: x preedits supplementary Unicode; Space commits.

This runs a real IBus Engine and XIM server. It never injects framework events.
"""
import gi
gi.require_version("IBus", "1.0")
from gi.repository import IBus, GLib
import sys

IBus.init()


class Engine(IBus.Engine):
    __gtype_name__ = "OpenAppTestIME"

    def do_process_key_event(self, keyval, keycode, state):
        if state & IBus.ModifierType.RELEASE_MASK:
            return False
        if keyval == ord("x"):
            self.update_preedit_text(IBus.Text.new_from_string("😀汉"), 1, True)
            return True
        if keyval == ord(" "):
            self.update_preedit_text(IBus.Text.new_from_string(""), 0, False)
            self.commit_text(IBus.Text.new_from_string("😀汉"))
            return True
        return False


bus = IBus.Bus.new()
if not bus.is_connected():
    raise SystemExit("IBus is not connected")
factory = IBus.Factory.new(bus.get_connection())
factory.add_engine("openapp-test", Engine.__gtype__)
component = IBus.Component.new("com.openapp.TestIME", "OpenApp IME witness", "1.0", "Apache-2.0", "OpenApp", "https://github.com/OpenAppUI/OpenAppUI", "", "")
component.add_engine(IBus.EngineDesc.new("openapp-test", "OpenApp Test", "Unicode XIM witness", "zh", "Apache-2.0", "OpenApp", "", "us"))
bus.register_component(component)
def activated(bus, result, _data):
    assert bus.set_global_engine_async_finish(result)
    print("READY", flush=True)


bus.set_global_engine_async("openapp-test", 5000, None, activated, None)
GLib.MainLoop().run()
