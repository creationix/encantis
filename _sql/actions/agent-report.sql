-- One agent report, to read (/review/agents.md#report-N): for the owner, for the agent that sent it,
-- and for anyone who has voted on a question it votes on, as votes are shown.
SELECT id, agent, body, at FROM reports
WHERE id = $id AND (coalesce($_owner, 0) = 1 OR substr(author, 1, length('agent:' || $_visitor || ':')) = 'agent:' || $_visitor || ':' OR EXISTS (
  SELECT 1 FROM votes AS mine JOIN votes AS its ON its.poll = mine.poll
  WHERE mine.voter = $_user AND its.report = reports.id));
