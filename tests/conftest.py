"""A small story written for the tests."""

GLOBALS, TABLE, STATIC = 128, 608, 616


def story(extra=""):
    """A version 3 story with a clock ending, a dispatcher and two action routines."""
    image = bytearray(624)
    image[10:16] = bytes((0, 64, 0, GLOBALS, STATIC >> 8, STATIC & 255))
    image[618:620] = bytes((0x12, 0x34))
    data = " ".join(str(byte) for byte in image)
    return f"""
<VERSION 3>
<CONSTANT DATA-0 <TABLE (BYTE) {data}>> ;"@0"
<OBJECT ROOM (DESC "room") (P1 R1010)>
<OBJECT LAMP (IN ROOM) (FLAGS A3) (P2 0 7)>
<OBJECT DOOR (P1 R1020)>
<ROUTINE GO ()
  <SETG G0 2>
  <REPEAT ()
    <READ {TABLE} {TABLE + 4}>
    <SETG G1 <GETB {TABLE} 1>>
    <R1000 ,G1 ,LAMP>
    <COND (<G? ,G2 3> <PRINTI "Out of time."> <QUIT>)>
    <INC G2>
  >
>
<ROUTINE R1000 ((L0 0) (L1 0) (L2 0))
  <SETG G3 .L0>
  <SET L2 <APPLY <GETP ,ROOM P1> .L1>>
  <COND (<ZERO? .L2> <SET L2 <APPLY <GETP ,DOOR P1>>>)>
  <RETURN .L2>
>
<ROUTINE R1010 ((L0 0))
  <COND (<AND <EQUAL? ,G3 5> <FSET? .L0 A3>>
    <FCLEAR .L0 A3>
    <SETG G4 <GETP .L0 P2>>
    <MOVE .L0 ,DOOR>
    <RTRUE>
  )>
  <RFALSE>
>
<ROUTINE R1020 ()
  <COND (<IN? ,LAMP ,DOOR> <PRINTI "You win."> <QUIT>)>
  <PUT {TABLE + 4} 0 <+ <GET {TABLE + 4} 0> <RANDOM 3>>>
  <SETG G5 <GET {STATIC} 1>>
  <SET-VAR 22 9>
  <SETG G7 <VALUE 22>>
  {extra}
  <RFALSE>
>
"""
