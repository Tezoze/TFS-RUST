"""A small reader for the Lua table constructors in the generated NPC scripts.

`parse_table(src, pos)` reads the table constructor that starts at `src[pos] == '{'`
and returns a `Table` with the char span of the table and of every field, so a caller
can drop or splice fields in the original text without reformatting it.
"""
import re

_TOKEN = re.compile(r'''
    (?P<ws>\s+|--[^\n]*)
  | (?P<str>"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*')
  | (?P<num>-?\d+(?:\.\d+)?)
  | (?P<name>[A-Za-z_][A-Za-z0-9_]*)
  | (?P<op>[{}\[\]=,;().:])
''', re.X | re.S)


class Ref:
    """A Lua expression that is not a literal (a variable or a call), kept as text."""

    def __init__(self, text):
        self.text = text

    def __repr__(self):
        return f'Ref({self.text!r})'


class Table:
    def __init__(self, start):
        self.start = start
        self.end = None
        self.array = []   # [(value, start, end)]
        self.hash = {}    # key -> value
        self.fields = []  # [(key or None, value, start, end)]

    def get(self, key, default=None):
        return self.hash.get(key, default)


def _unescape(s):
    body = s[1:-1]
    return re.sub(r'\\(.)', lambda m: {'n': '\n', 't': '\t'}.get(m.group(1), m.group(1)), body)


class _Lexer:
    def __init__(self, src, pos):
        self.src = src
        self.pos = pos

    def peek(self):
        while True:
            m = _TOKEN.match(self.src, self.pos)
            if not m:
                raise ValueError(f'lua: cannot read at {self.pos}: {self.src[self.pos:self.pos + 40]!r}')
            if m.lastgroup == 'ws':
                self.pos = m.end()
                continue
            return m

    def next(self):
        m = self.peek()
        self.pos = m.end()
        return m


def _value(lx):
    m = lx.peek()
    kind, text = m.lastgroup, m.group(0)
    if text == '{':
        return _table(lx)
    lx.next()
    if kind == 'str':
        return _unescape(text)
    if kind == 'num':
        return float(text) if '.' in text else int(text)
    if kind == 'name':
        if text == 'true':
            return True
        if text == 'false':
            return False
        if text == 'nil':
            return None
        # variable, index or call: keep the raw text up to the next , or } at depth 0
        start, depth = m.start(), 0
        while True:
            t = lx.peek()
            g = t.group(0)
            if g in '([{':
                depth += 1
            elif g in ')]}':
                if depth == 0:
                    break
                depth -= 1
            elif g in ',;' and depth == 0:
                break
            lx.next()
        return Ref(lx.src[start:lx.pos].strip())
    raise ValueError(f'lua: unexpected {text!r} at {m.start()}')


def _table(lx):
    m = lx.next()
    assert m.group(0) == '{'
    t = Table(m.start())
    while True:
        m = lx.peek()
        if m.group(0) == '}':
            lx.next()
            t.end = m.end()
            return t
        start = m.start()
        key = None
        if m.lastgroup == 'name':
            save = lx.pos
            lx.next()
            if lx.peek().group(0) == '=':
                lx.next()
                key = m.group(0)
            else:
                lx.pos = save
        elif m.group(0) == '[':
            lx.next()
            key = _value(lx)
            assert lx.next().group(0) == ']'
            assert lx.next().group(0) == '='
        val = _value(lx)
        end = lx.pos
        t.fields.append((key, val, start, end))
        if key is None:
            t.array.append((val, start, end))
        else:
            t.hash[key] = val
        if lx.peek().group(0) in ',;':
            lx.next()


def parse_table(src, pos):
    return _table(_Lexer(src, pos))
