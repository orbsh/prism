# pyright: reportUndefinedVariable=false
# `@page`, `create`, `frame` and `text` come from the venue prelude, injected into this module's
# namespace before a body runs.
"""The venue's first page (ADR-0061): a booth draws it; the gateway only routes and prefixes.

The client runtime reports where the browser stands, the venue's one location door finds this
table, and the answer is a frame tree the renderer creates. Every name here is the booth's own
(bare); the venue's namespace and its text variants come in as facts (`venue`), so nothing in
this file spells `ui:` or a class string.
"""


@page("/hello")
def hello(where):
    return [
        create(
            frame(
                text("hello from a booth", variant="heading-1"),
                text("drawn at " + str(where.get("path"))),
                id="hello",
            )
        )
    ]