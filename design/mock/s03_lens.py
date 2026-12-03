"""03 · LENS: highlight a tool call and see every file it changed.

The lens rises over whatever the operator was looking at. It lists every file
the call created, modified, renamed or removed (including the ones the agent
never mentioned), the processes it started, and how sure Leash is of each line.
"""
import s02_agent


def build():
    return s02_agent.build(with_lens=True)
