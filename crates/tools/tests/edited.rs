//! An edited document answers as one that is opened with its text
//! (`spec --edited`), and a fix leaves no error (`spec --fixes`): a part of
//! the programs that the commands go through.

#[test]
fn an_edited_document_is_one_that_is_opened() {
    let (programs, differ) = encantis_tools::edited::differences(60);
    assert!(programs > 80, "{programs}");
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

#[test]
fn a_fix_leaves_no_error() {
    let (fixes, wrong) = encantis_tools::fixes::differences(1, 4000);
    assert!(fixes > 1000, "{fixes}");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
