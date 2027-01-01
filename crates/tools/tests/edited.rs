//! An edited document answers as one that is opened with its text
//! (`spec --edited`): a part of the programs that the command goes through.

#[test]
fn an_edited_document_is_one_that_is_opened() {
    let (programs, differ) = encantis_tools::edited::differences(60);
    assert!(programs > 80, "{programs}");
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}
