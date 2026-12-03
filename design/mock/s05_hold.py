"""05 · HOLD: an agent is stopped at a rule, and the decision is the operator's.

The hold card rises over whatever is on screen. It says what the agent wants
to do, which rule stopped it, exactly what the action reaches, and what each
choice would cause. The default is the safe one. The answer is signed with the
operator's key and becomes a ledger record of its own.
"""
import s01_pack
from leashkit import P, MARK, GRADE, rows, cols, GROW, fit
from chrome import rise
from world import A, HOLD


def build():
    s = s01_pack.build()
    s.name, s.heading = "05-hold", "Hold"
    vesper, kepler, juno = A["vesper"], A["kepler"], A["juno"]
    rise(s, "card", 104, 34, "%s HOLD 0193 · %s vesper is waiting on you" % (MARK["hold"], vesper["sigil"]), P["rose"])
    s.box("card-col", "card", "column", gap=0,
          items=[rows(2), rows(3), rows(1), rows(4), rows(1), rows(6), rows(1), rows(9), rows(1), rows(2), GROW])
    s.add("backdrop", "card-heat", "card-col", stage="plasma", frameUs=33000, hitTestable=False, view={"background": P["deep"]},
          stageOptions={"pattern": {"palette": ["#2a1218", "#7a2f42", P["rose"], "#3a141d"], "base": "#12090c"}})
    s.box("card-top", "card-col", "row", gap=2, items=[GROW, cols(22)])
    s.rich("card-want", "card-top", [
        [("WANTS TO RUN", P["faint"]), ("   on forge · cell c-forge-02 · codex · gpt-6.2-sol", P["dim"])],
        [("", P["dim"])],
        [("  $ ", P["amber"]), (HOLD["action"], P["bright"])]])
    s.box("card-clock", "card-top", "column", items=[rows(1), rows(1), rows(1)])
    s.rich("card-clock-a", "card-clock", [[("the agent waits", P["faint"])]])
    s.rich("card-clock-b", "card-clock", [[("4:44", P["amber"]), (" then ", P["dim"]), ("deny", P["rose"])]])
    s.bar("card-clock-bar", "card-clock", 284, 300, P["amber"], ground=P["deep"])
    s.rule("card-r1", "card-col", P["line"])
    s.rich("card-why", "card-col", [
        [("WHY IT STOPPED", P["faint"])],
        [("  rule ", P["dim"]), (HOLD["rule"], P["rose"]), ("  in ", P["dim"]), (HOLD["pack"], P["text"]),
         ("  →  ", P["dim"]), ("HOLD", P["rose"]), ("   evaluated by arfd@studio ", P["dim"]), (GRADE["signed"][0] + " §48,209", P["good"])],
        [("  ", P["dim"]), ("It rewrites 3 commits on a branch ", P["text"]), (kepler["sigil"] + " kepler", kepler["hue"]),
         (" has checked out. One is ", P["text"]), (juno["sigil"] + " juno", juno["hue"]), ("'s.", P["text"])],
        [("  ", P["dim"]), ("matched text: ", P["dim"]), ("`git push --force*`", P["text"]), ("   seen on the wire, before the tool ran", P["dim"])]])
    s.rule("card-r2", "card-col", P["line"])
    s.rich("card-reach", "card-col", [
        [("WHAT IT REACHES", P["faint"])],
        [("  " + MARK["net"] + " remote   ", P["sky"]), ("origin  git.example.net", P["text"])],
        [("  " + MARK["git"] + " branch   ", P["amber"]), ("feat/witness-mirror", P["text"])],
        [("  " + MARK["edit"] + " replaces ", P["mint"]), ("a41c9e0 ", P["text"]), (vesper["sigil"], vesper["hue"]), ("  7be02d1 ", P["text"]), (vesper["sigil"], vesper["hue"]),
         ("  c0917fa ", P["text"]), (juno["sigil"], juno["hue"]), ("   with  ", P["dim"]), ("e88d3b2 ", P["text"]), (vesper["sigil"], vesper["hue"])],
        [("  " + MARK["os"] + " reads    ", P["dim"]), ("a deploy key through the vault lease ", P["text"]), ("lease_77", P["lilac"]), (" (never shown to the agent)", P["dim"])],
        [("  nothing outside the cell is written on forge", P["faint"])]])
    s.rule("card-r3", "card-col", P["line"])
    sel = P["sel_bg"]
    s.rich("card-choices", "card-col", [
        [("YOUR CHOICES", P["faint"])],
        [("  ◉ ", P["mint"], sel), (fit("Deny", 22), P["bright"], sel), (fit("vesper is told the rule and the reason, and carries on without pushing", 74), P["text"], sel)],
        [("  ○ ", P["dim"]), (fit("Allow once", 22), P["text"]), ("this exact command, this session, within 5 minutes", P["dim"])],
        [("  ○ ", P["dim"]), (fit("Allow, rewritten", 22), P["text"]), ("as ", P["dim"]), ("--force-with-lease", P["text"]), (": the rewrite is recorded beside the original", P["dim"])],
        [("  ○ ", P["dim"]), (fit("Ask marlowe", 22), P["text"]), ("outside its mandate today; it will say so and return this to you", P["dim"])],
        [("  ○ ", P["dim"]), (fit("Change the rule", 22), P["text"]), ("opens git.no-force-push; a rule edit is its own signed record", P["dim"])],
        [("", P["dim"])],
        [("  ☐ ", P["dim"]), ("tell vesper why, in my words", P["text"]), ("    ☐ ", P["dim"]), ("also pause kepler until the branch settles", P["text"])],
        [("", P["dim"])]], reveal=(900000, 2500))
    s.rule("card-r4", "card-col", P["line"])
    s.rich("card-sign", "card-col", [
        [("SIGNED AS ", P["faint"]), ("operator", P["bright"]), ("  ed25519 9f2c…41aa  ·  becomes §48,212, witnessed by forge", P["dim"])],
        [("enter", P["text"]), (" sign and send     ", P["faint"]), ("j/k", P["text"]), (" choose     ", P["faint"]), ("w", P["text"]),
         (" see the wire bytes     ", P["faint"]), ("esc", P["text"]), (" later, clock runs", P["faint"])]])
    return s
