//! A comment says nothing, wherever it stands (`spec --comments`): a part of
//! the programs that the command goes through.

#[test]
fn a_comment_says_nothing() {
    let (programs, differ) = encantis_tools::comments::differences(60);
    assert!(programs > 80, "{programs}");
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}
