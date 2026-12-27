"""Local Tk presentation for the Rook MCP host."""
from math import ceil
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

    def ask_field(self, message, title, deadline, *, revoked=None):
        return self._ask('Share contact information', message, deadline, 'Share', '', field=title, revoked=revoked)

    def ask_open(self, message, entry, deadline, *, revoked=None):
        return self._ask('Open sign-in page', f'{message}\n\n{entry}', deadline, 'Open browser', False, revoked=revoked)

    def _ask(self, title, message, deadline, accept_label, decline, *, field=None, revoked=None):
        if time.monotonic() >= deadline:
            return None
        window = tk.Toplevel(self.root)
        window.title(title)
        frame = ttk.Frame(window, padding=20)
        frame.grid(sticky='nsew')
        ttk.Label(frame, text=message, justify='left', wraplength=420).grid(sticky='w', pady=(0, 14))

        result = None
        monitor = None
        timer = None
        error = None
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

        def monitor_prompt():
            nonlocal monitor, error
            try:
                if revoked():
                    finish(None)
                    return
            except Exception as exc:
                error = exc
                finish(None)
                return
            monitor = self.root.after(50, monitor_prompt)

        # A repeated Return from a preceding form must not launch the browser.
        focus = frame
        if field:
            ttk.Label(frame, text=field).grid(sticky='w')
            focus = ttk.Entry(frame, textvariable=value, width=42)
            focus.grid(sticky='ew', pady=(4, 14))
            value.trace_add('write', check_value)
            check_value()
        else:
            frame.bind('<Return>', lambda _: 'break')
            frame.bind('<KP_Enter>', lambda _: 'break')

        hint = 'Enter to share · Skip to leave unchanged' if field else 'Choose Open browser to continue'
        ttk.Label(frame, text=f'{hint} · Esc to cancel', wraplength=420).grid(sticky='w')
        remaining = tk.StringVar(master=window)
        ttk.Label(frame, textvariable=remaining, width=32).grid(sticky='w', pady=(4, 14))

        def countdown():
            nonlocal timer
            timer = None
            left = deadline - time.monotonic()
            if left <= 0:
                finish(None)
                return
            seconds = ceil(left)
            remaining.set(f'Time left {seconds // 60}:{seconds % 60:02d}')
            # Recompute from the original cutoff even after a delayed callback.
            timer = self.root.after(max(1, ceil((left - (seconds - 1)) * 1000)), countdown)

        buttons.grid(sticky='e')
        ttk.Button(buttons, text='Cancel', command=lambda: finish(None)).pack(side='left', padx=(0, 8))
        ttk.Button(buttons, text='Skip' if field else 'Decline', command=lambda: finish(decline)).pack(side='left')
        accept.configure(command=confirm)
        accept.pack(side='left', padx=(8, 0))
        if field:
            focus.bind('<Return>', lambda _: confirm())
            focus.bind('<KP_Enter>', lambda _: confirm())
        window.bind('<Escape>', lambda _: finish(None))
        window.protocol('WM_DELETE_WINDOW', lambda: finish(None))
        window.resizable(False, False)
        focus.focus_set()
        timer = self.root.after(0, countdown)
        if revoked:
            monitor = self.root.after(50, monitor_prompt)
        try:
            self.root.wait_window(window)
            if error:
                raise error
            return result
        finally:
            if timer:
                self.root.after_cancel(timer)
            if monitor:
                self.root.after_cancel(monitor)
