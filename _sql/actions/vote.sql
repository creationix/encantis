-- Cast or change a vote on one question of a review page.
-- @signed-in
-- @require length($poll) BETWEEN 1 AND 80 AND $poll NOT GLOB '*[^a-z0-9-]*' : A question id is lowercase letters, digits and dashes.
-- @require length($choice) BETWEEN 1 AND 20 : Pick an option.
-- @require length($comment) <= 4000 : A comment is at most 4000 characters.
-- @require $choice != 'other' OR length(trim($comment)) > 0 : Say what you'd do instead, in the comment.
-- @notify-owner Review vote on {$poll}: {$choice}
INSERT INTO votes (poll, voter, name, picture, owner, choice, comment)
VALUES ($poll, $_user, $_name, $_picture, coalesce($_owner, 0), $choice, $comment)
ON CONFLICT (poll, voter) DO UPDATE SET
  choice = excluded.choice, comment = excluded.comment, name = excluded.name,
  picture = excluded.picture, owner = excluded.owner, at = datetime('now');
