//! Decks written before the product was renamed still read the same.

use sf_nastran::read_bdf;

const DECK: &str = "ID FEMOS,DECK
APP DISPLACEMENT
SOL 1,0
TIME 60
CEND
BEGIN BULK
$ FEMOS Title : Wing
$ FEMOS Units : mm, N
$ FEMOS Group 1 : Skin
$ FEMOS GroupNodes 1 : 1 THRU 2
GRID,1,,0.,0.,0.
GRID,2,,1.,0.,0.
ENDDATA
";

#[test]
fn comments_and_header_under_the_old_name_are_understood() {
    let old = DECK
        .replace("ID FEMOS,", "ID STRESSFIELD,")
        .replace("$ FEMOS ", "$ Stressfield ");
    let new = read_bdf(DECK).unwrap().model;
    assert_eq!(new.title, "Wing");
    assert_eq!(new.groups.get(&1).map(|g| g.nodes.len()), Some(2));
    assert_eq!(read_bdf(&old).unwrap().model, new);
}
