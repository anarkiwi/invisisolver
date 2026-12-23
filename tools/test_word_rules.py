"""Prove the native e-graph equations over word arrays and modular arithmetic."""

from pathlib import Path

import z3


def prove(assertion):
    """A satisfiable negation gives a counterexample to the extracted rule."""
    solver = z3.Solver()
    solver.add(z3.parse_smt2_string(f"""
        (define-sort W () (_ BitVec 16))
        (declare-const ?m (Array W W))
        (declare-const ?p Bool)
        (declare-const ?x W)
        (declare-const ?y W)
        (declare-const ?a W)
        (declare-const ?b W)
        (declare-const ?d W)
        (declare-const n W)
        (define-fun zero () W #x0000)
        (define-fun literal ((x W)) W x)
        (assert (not {assertion}))
    """))
    assert solver.check() == z3.unsat, assertion


def test_word_rules():
    """Check plain equations directly and each recurrence by induction on n."""
    for line in Path("src/ir/word.rules").read_text(encoding="utf8").splitlines():
        left, right = line.split(" => ")
        if left.startswith("(repeat "):
            body = left.removeprefix("(repeat n ?x ")[:-1]
            assert left == f"(repeat n ?x {body})"
            initial = right.replace(" n ", " zero ")
            successor = right.replace(" n ", " (bvadd n #x0001) ")
            update = body.replace("?x", right)
            prove(f"(= {initial} ?x)")
            prove(f"(= {successor} {update})")
        else:
            prove(f"(= {left} {right})")
