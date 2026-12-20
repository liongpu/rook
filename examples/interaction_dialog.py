"""Local Tk presentation for the Rook MCP host."""
import time
import tkinter as tk
from tkinter import ttk
from unicodedata import category


class Dialogs:
    def __init__(self):
        if tk.TkVersion < 8.6:
            raise RuntimeError('Desktop prompts require Tk 8.6 or later')
        self.root = tk.Tk(className='Rook')
        self.root.withdraw()

    def close(self):
        self.root.destroy()

    def ask_field(self, message, title, deadline):
        return self._ask('Share contact information', message, deadline, 'Share', '', field=title)

    def ask_open(self, message, entry, deadline):
        return self._ask('Open sign-in page', f'{message}\n\n{entry}', deadline, 'Open browser', False)

    def _ask(self, title, message, deadline, accept_label, decline, *, field=None):
        if time.monotonic() >= deadline:
            return None
        window = tk.Toplevel(self.root)
        window.title(title)
        frame = ttk.Frame(window, padding=20)
        frame.grid(sticky='nsew')
        ttk.Label(frame, text=message, justify='left', wraplength=420).grid(sticky='w', pady=(0, 14))

        result = None
        value = tk.StringVar(master=window)
        buttons = ttk.Frame(frame)
        accept = ttk.Button(buttons, text=accept_label)

        def finish(answer):
            nonlocal result
            if time.monotonic() < deadline:
                result = answer
            window.destroy()

        def check_value(*_):
            contents = value.get()
            valid = (0 < len(contents) <= 256 and contents.strip()
                     and all(category(char) != 'Cc' for char in contents))
            accept.state(['!disabled'] if valid else ['disabled'])

        def confirm():
            if not accept.instate(['disabled']):
                finish(value.get() if field else True)

        focus = accept
        if field:
            ttk.Label(frame, text=field).grid(sticky='w')
            focus = ttk.Entry(frame, textvariable=value, width=42)
            focus.grid(sticky='ew', pady=(4, 14))
            value.trace_add('write', check_value)
            check_value()

        buttons.grid(sticky='e')
        ttk.Button(buttons, text='Skip' if field else 'Decline', command=lambda: finish(decline)).pack(side='left')
        accept.configure(command=confirm)
        accept.pack(side='left', padx=(8, 0))
        if field:
            window.bind('<Return>', lambda _: confirm())
        window.bind('<Escape>', lambda _: finish(None))
        window.protocol('WM_DELETE_WINDOW', lambda: finish(None))
        window.resizable(False, False)
        focus.focus_set()
        wait_ms = max(1, int((deadline - time.monotonic()) * 1000) + 1)
        timer = self.root.after(wait_ms, lambda: finish(None))
        try:
            self.root.wait_window(window)
            return result
        finally:
            self.root.after_cancel(timer)
