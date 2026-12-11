# Card w5-120b trybuild fixture catalog: a message that passes an OPTION to
# NUMBER() (refused where a `tr!` names it: the runtime would print "NUMBER()"
# and log nothing) beside one that does not (a `tr!` naming it compiles — the
# refusal is per call site, one bad message does not break the others).
plain-count = { NUMBER($n) } files
tidy-count = { NUMBER($n, minimumFractionDigits: 2) } files
