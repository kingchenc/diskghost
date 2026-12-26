"""The charts, as SVG: each once for a light page and once for a dark one."""

from html import escape

THEMES = {
    "light": {
        "page": "#ffffff", "ink": "#1b1e27", "soft": "#5b6170", "line": "#e3e6ee",
        "ours": "#6d4aff", "others": "#8d93a3",
    },
    "dark": {
        "page": "#0d1117", "ink": "#e8eaf0", "soft": "#9aa1b1", "line": "#2a2f3a",
        "ours": "#9b83ff", "others": "#6f7686",
    },
}
FONT = "system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif"
WIDE = 860


class Drawing:
    def __init__(self, theme, title, about):
        self.c, self.title, self.about, self.parts = THEMES[theme], title, about, []

    def text(self, x, y, words, size=13, color="ink", anchor="start", bold=False):
        weight = ' font-weight="600"' if bold else ""
        self.parts.append(
            f'<text x="{x:.1f}" y="{y:.1f}" font-size="{size}" fill="{self.c[color]}" '
            f'text-anchor="{anchor}"{weight}>{escape(words)}</text>'
        )

    def line(self, points, color, width=1.0):
        at = " ".join(f"{x:.1f},{y:.1f}" for x, y in points)
        self.parts.append(
            f'<polyline points="{at}" fill="none" stroke="{self.c[color]}" '
            f'stroke-width="{width}" stroke-linejoin="round" stroke-linecap="round"/>'
        )

    def bar(self, x, y, long, thick, color):
        """Square where it begins, round where it ends."""
        r = min(4, long / 2)
        self.parts.append(
            f'<path d="M{x:.1f},{y:.1f}h{long - r:.1f}a{r:.1f},{r:.1f} 0 0 1 {r:.1f},{r:.1f}'
            f'v{thick - 2 * r:.1f}a{r:.1f},{r:.1f} 0 0 1 -{r:.1f},{r:.1f}h-{long - r:.1f}z" '
            f'fill="{self.c[color]}"/>'
        )

    def dot(self, x, y, color):
        self.parts.append(
            f'<circle cx="{x:.1f}" cy="{y:.1f}" r="4" fill="{self.c[color]}" '
            f'stroke="{self.c["page"]}" stroke-width="2"/>'
        )

    def done(self, high):
        return (
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDE} {high:.0f}" '
            f'width="{WIDE}" height="{high:.0f}" role="img" font-family="{FONT}">'
            f"<title>{escape(self.title)}</title><desc>{escape(self.about)}</desc>"
            f'<rect width="100%" height="100%" rx="10" fill="{self.c["page"]}"/>'
            + "".join(self.parts)
            + "</svg>\n"
        )


def bars(theme, title, about, panels, say):
    """Panels in two columns: (name, [(who, value, ours)]), the smallest value first.

    Each panel has a scale of its own; every bar has its value beside it.
    """
    d = Drawing(theme, title, about)
    d.text(24, 34, title, 17, bold=True)
    d.text(24, 54, about, 12.5, "soft")
    column, name_wide, value_wide, step = (WIDE - 48 - 32) / 2, 146, 74, 22
    y = 84
    for i in range(0, len(panels), 2):
        row = panels[i : i + 2]
        for k, (name, rows) in enumerate(row):
            x = 24 + k * (column + 32)
            d.text(x, y, name, 13, bold=True)
            if not rows:
                d.text(x, y + 26, "not measured here", 12.5, "soft")
                continue
            most = max(v for _, v, _ in rows)
            left, room = x + name_wide, column - name_wide - value_wide
            for n, (who, value, ours) in enumerate(rows):
                at = y + 14 + n * step
                d.text(left - 8, at + 12, who, 12.5, "ink" if ours else "soft", "end", ours)
                long = max(room * value / most, 2)
                d.bar(left, at + 1, long, 14, "ours" if ours else "others")
                d.text(left + long + 6, at + 12, say(value), 12.5, "ink", bold=ours)
            d.line([(left, y + 10), (left, y + 14 + len(rows) * step)], "line")
        y += 14 + max((len(rows) for _, rows in row), default=1) * step + 34
    return d.done(y - 14)


def spread(marks, gap, top, foot):
    """Heights for labels that keep `gap` between them, as near to their marks as goes,
    and none above `top` or below `foot`, as long as they have room there."""
    order = sorted(range(len(marks)), key=lambda i: marks[i])
    at = [marks[i] for i in order]
    for _ in range(200):
        moved = False
        for i in range(1, len(at)):
            short = gap - (at[i] - at[i - 1])
            if short > 0.01:
                at[i - 1] -= short / 2
                at[i] += short / 2
                moved = True
        if not moved:
            break
    for i in range(len(at)):
        at[i] = max(at[i], top + i * gap)
    for i in range(len(at)):
        at[-1 - i] = min(at[-1 - i], foot - i * gap)
    out = [0.0] * len(marks)
    for i, k in enumerate(order):
        out[k] = at[i]
    return out


def ticks(most):
    """Round numbers from zero to above `most`."""
    step = 10.0**-4
    while True:
        for by in (1, 2, 5):
            if most / (step * by) <= 4:
                n, at = 0, []
                while not at or at[-1] < most:
                    at.append(n * step * by)
                    n += 1
                return at
        step *= 10


def over_time(theme, title, about, dates, panels, say):
    """Panels in two columns: (name, [(who, [value or None], ours)]), one value a date."""
    d = Drawing(theme, title, about)
    d.text(24, 34, title, 17, bold=True)
    d.text(24, 54, about, 12.5, "soft")
    column, high = (WIDE - 48 - 32) / 2, 170
    y = 84
    for i in range(0, len(panels), 2):
        for k, (name, series) in enumerate(panels[i : i + 2]):
            x = 24 + k * (column + 32)
            d.text(x, y, name, 13, bold=True)
            series = [s for s in series if any(v is not None for v in s[1])]
            if not series:
                d.text(x, y + 26, "not measured here", 12.5, "soft")
                continue
            scale = ticks(max(v for _, vs, _ in series for v in vs if v is not None))
            left, right, top, foot = x + 52, x + column - 112, y + 18, y + 18 + high
            up = lambda v: foot - (foot - top) * v / scale[-1]
            over = lambda n: left + (right - left) * (n / (len(dates) - 1) if len(dates) > 1 else 0.5)
            for t in scale:
                d.line([(left, up(t)), (right, up(t))], "line")
                d.text(left - 8, up(t) + 4, say(t), 11.5, "soft", "end")
            d.text(over(0), foot + 18, dates[0], 11.5, "soft", "middle")
            if len(dates) > 1:
                d.text(over(len(dates) - 1), foot + 18, dates[-1], 11.5, "soft", "middle")
            ends = []
            for who, values, ours in sorted(series, key=lambda s: s[2]):
                points = [(over(n), up(v)) for n, v in enumerate(values) if v is not None]
                color = "ours" if ours else "others"
                if len(points) > 1:
                    d.line(points, color, 2.5 if ours else 1.5)
                d.dot(*points[-1], color)
                ends.append((who, points[-1], ours))
            for (who, (px, py), ours), at in zip(ends, spread([p[1] for _, p, _ in ends], 14, top, foot)):
                d.line([(px + 6, py), (right + 12, at)], "line")
                d.text(right + 16, at + 4, who, 11.5, "ink" if ours else "soft", bold=ours)
        y += high + 66
    return d.done(y - 14)
