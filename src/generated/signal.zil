<VERSION ZIP>
<CONSTANT RELEASEID 1>
<CONSTANT GAME-BANNER "The Last Crossing|A night on Gull Rock.">
<ROUTINE GO ()
    <INIT-STATUS-LINE>
    <V-VERSION> <CRLF>
    <TELL "The ferry is approaching the reef. Restore the horn and the beacon. Check the log for the safe channel." CR>
    <SETG HERE ,PLACE0>
    <MOVE ,PLAYER ,HERE>
    <V-LOOK>
    <MAIN-LOOP>>
@FLAGS
<INSERT-FILE "parser">

<GLOBAL SIGNALING <>>
<GLOBAL CALLED <>>
@DECLARE
<GLOBAL LAMP-LIT <>>

@ROOMS

<OBJECT DESK (IN PLACE1) (DESC "oak desk") (SYNONYM DESK DRAWER)
    (FLAGS CONTBIT OPENABLEBIT VOWELBIT)>
<OBJECT CABINET (IN PLACE2) (DESC "supply cabinet") (SYNONYM CABINET LOCKER)
    (FLAGS CONTBIT OPENABLEBIT LOCKEDBIT) (ACTION CABINET-F)>
<ROUTINE CABINET-F ()
    <COND (<AND <VERB? UNLOCK> <PRSO? ,CABINET> <PRSI? ,BRASSKEY>>
        <FCLEAR ,CABINET ,LOCKEDBIT>
        <TELL "The key turns in the lock." CR>)>>

<OBJECT LANTERN (IN PLACE@LAMP) (DESC "storm lantern") (SYNONYM LANTERN LAMP)
    (FLAGS DEVICEBIT TAKEBIT) (ACTION LANTERN-F)>
<ROUTINE LANTERN-F ()
    <COND (<VERB? TURN-ON>
        <SETG LAMP-LIT T> <FSET ,LANTERN ,ONBIT> <FSET ,LANTERN ,LIGHTBIT> <NOW-LIT?>
        <TELL "The lantern glows." CR>)
          (<VERB? TURN-OFF>
        <SETG LAMP-LIT <>> <FCLEAR ,LANTERN ,ONBIT> <FCLEAR ,LANTERN ,LIGHTBIT> <NOW-DARK?>
        <TELL "The lantern goes out." CR>)>>

<OBJECT KEEPER (IN PLACE@KEEPER) (DESC "Mara") (SYNONYM MARA KEEPER WOMAN)
    (FLAGS NARTICLEBIT PERSONBIT FEMALEBIT) (ACTION KEEPER-F)>
<ROUTINE KEEPER-F ()
    <COND (<AND <VERB? GIVE> <PRSO? ,LOCKET> <PRSI? ,KEEPER> <IN? ,LOCKET ,PLAYER>>
        <REMOVE ,LOCKET>
        <MOVE ,@REWARD ,PLAYER>
        <SETG SCORE <+ ,SCORE 1>>
        <TELL "Mara takes the locket and gives you the @GIFT." CR>)
          (<VERB? EXAMINE>
        <COND (<IN? ,@REWARD ,KEEPER>
            <TELL "Mara offers you the @GIFT if you return her locket." CR>)
              (ELSE <TELL "Mara is watching the fog." CR>)>)>>

<OBJECT BRASSKEY (IN @KEY) (DESC "brass key") (SYNONYM KEY) (ADJECTIVE BRASS)
    (FLAGS TAKEBIT TOOLBIT)>
<OBJECT LOCKET (IN @LOCKET) (DESC "silver locket") (SYNONYM LOCKET PENDANT)
    (ADJECTIVE SILVER) (FLAGS TAKEBIT)>
<OBJECT LENS (IN @LENS) (DESC "glass lens") (SYNONYM LENS PRISM)
    (ADJECTIVE GLASS) (FLAGS TAKEBIT)>
<OBJECT GEAR (IN @GEAR) (DESC "bronze gear") (SYNONYM GEAR COG)
    (ADJECTIVE BRONZE) (FLAGS TAKEBIT)>
<OBJECT JOURNAL (IN PLACE@LOG) (DESC "ship's log") (SYNONYM LOG JOURNAL BOOK)
    @FIELD (FLAGS READBIT TAKEBIT) (ACTION LOG-F)>
<ROUTINE LOG-F ()
    <COND (<VERB? READ EXAMINE>
        <COND (<NOT @TEST> @WRITE <SETG SCORE <+ ,SCORE 1>>)>
        <TELL "Signal @COLOR to guide the ferry past the reef." CR>)>>

<OBJECT GEARBOX (IN PLACE3) (DESC "gearbox") (SYNONYM GEARBOX MECHANISM)
    (FLAGS CONTBIT OPENBIT) (CAPACITY 5)>
<OBJECT HORN (IN PLACE3) (DESC "foghorn") (SYNONYM FOGHORN HORN CORD)
    (ACTION HORN-F)>
<ROUTINE HORN-F ()
    <COND (<VERB? EXAMINE> <TELL "Fit the gear, then pull the cord." CR>)
          (<VERB? PULL>
           <COND (<NOT <IN? ,GEAR ,GEARBOX>> <TELL "The gearbox is empty." CR>)
                 (,SIGNALING <TELL "The ferry is waiting." CR>)
                 (ELSE
                  <COND (<NOT ,CALLED> <SETG CALLED T> <SETG SCORE <+ ,SCORE 1>>)>
                  <SETG SIGNALING T>
                  <QUEUE I-FOG @START>
                  <TELL "Two blasts answer. You have @TURNS turns to signal." CR>)>)>>
<ROUTINE I-FOG ()
    <SETG SIGNALING <>>
    <TELL "The ferry has passed the gap in the fog. Sound the horn again." CR>>

<OBJECT SOCKET (IN PLACE6) (DESC "beacon socket") (SYNONYM SOCKET BEACON)
    (FLAGS CONTBIT OPENBIT) (CAPACITY 5)>
<OBJECT RED-BUTTON (IN PLACE6) (DESC "red button") (SYNONYM BUTTON) (ADJECTIVE RED)>
<OBJECT GREEN-BUTTON (IN PLACE6) (DESC "green button") (SYNONYM BUTTON) (ADJECTIVE GREEN)>
<ROUTINE GALLERY-F (RARG)
    <COND (<AND <==? .RARG ,M-BEG> <VERB? PUSH> <PRSO? ,RED-BUTTON ,GREEN-BUTTON>>
           <COND (<NOT <IN? ,LENS ,SOCKET>> <TELL "The beacon needs a lens." CR>)
                 (<NOT ,SIGNALING> <TELL "First sound the foghorn." CR>)
                 (<NOT @TEST> <TELL "Check the log." CR>)
                 (<PRSO? ,@BUTTON>
                  <SETG SCORE <+ ,SCORE 1>>
                  <TELL "The ferry clears the reef. You have won." CR> <QUIT>)
                 (ELSE <TELL "The ferry is lost." CR> <QUIT>)>)>>
