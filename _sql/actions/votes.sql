-- The votes on a page's questions ($polls: a JSON list of ids). A question's votes are shown only to
-- someone who has voted on it, and to the owner, so that nobody is swayed before choosing.
SELECT poll, choice, comment, name, picture, owner, report, at, voter = $_user AS mine
FROM votes
WHERE poll IN (SELECT value FROM json_each($polls))
  AND (coalesce($_owner, 0) = 1 OR EXISTS (
    SELECT 1 FROM votes AS v WHERE v.poll = votes.poll AND v.voter = $_user))
ORDER BY poll, at;
