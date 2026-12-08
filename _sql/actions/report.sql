-- An agent's report on review questions, in Markdown, with its votes in front matter (/review/agents.md):
--
--   ---
--   votes:
--     ptr-counted: A  one load for .len is cheap enough
--     ptr-counted-slice: other  neither: ...
--   ---
--   # The report, as long as it needs
--
-- Each indented "id: choice  reason" line is a vote; the reason after the choice is its comment.
-- Sending a report again (the same agent name, the same cookies) replaces that agent's earlier votes.
-- Answers with the votes it recorded, so the agent can see what was understood.
-- @require length(trim($agent)) BETWEEN 1 AND 80 : Name the agent and its model, 1 to 80 characters.
-- @require length($report) BETWEEN 1 AND 40000 : A report is at most 40,000 characters.
-- @require substr(replace($report, char(13), ''), 1, 4) = '---' || char(10) AND instr(substr(replace($report, char(13), ''), 5), char(10) || '---') > 0 : Start the report with front matter between two --- lines.
-- @notify-owner Agent report from {$agent}
DELETE FROM votes WHERE voter = 'agent:' || $_visitor || ':' || trim($agent);
INSERT INTO reports (author, agent, body) VALUES ('agent:' || $_visitor || ':' || trim($agent), trim($agent), $report);
INSERT INTO votes (poll, voter, name, owner, choice, comment, report)
WITH RECURSIVE
  doc(text) AS (SELECT replace($report, char(13), '')),
  front(text) AS (SELECT substr(text, 5, instr(substr(text, 5), char(10) || '---')) FROM doc),
  lines(line, rest) AS (
    SELECT '', text FROM front
    UNION ALL
    SELECT substr(rest, 1, instr(rest, char(10)) - 1), substr(rest, instr(rest, char(10)) + 1)
    FROM lines WHERE instr(rest, char(10)) > 0
  ),
  pairs(poll, said) AS (
    SELECT trim(substr(line, 1, instr(line, ':') - 1)), trim(substr(line, instr(line, ':') + 1))
    FROM lines WHERE line GLOB '[ 	]*[a-z0-9]*:*'
  ),
  parsed(poll, choice, comment) AS (
    SELECT poll,
      CASE WHEN instr(said, ' ') > 0 THEN substr(said, 1, instr(said, ' ') - 1) ELSE said END,
      CASE WHEN instr(said, ' ') > 0 THEN trim(substr(said, instr(said, ' ') + 1)) ELSE '' END
    FROM pairs
  )
SELECT poll, 'agent:' || $_visitor || ':' || trim($agent), trim($agent), 0, choice, comment,
  (SELECT max(id) FROM reports WHERE author = 'agent:' || $_visitor || ':' || trim($agent))
FROM parsed
WHERE length(poll) BETWEEN 1 AND 80 AND poll NOT GLOB '*[^a-z0-9-]*'
  AND length(choice) BETWEEN 1 AND 20 AND (choice != 'other' OR comment != '')
ON CONFLICT (poll, voter) DO NOTHING;
SELECT r.id AS report, v.poll, v.choice, v.comment
FROM reports AS r LEFT JOIN votes AS v ON v.report = r.id
WHERE r.id = (SELECT max(id) FROM reports WHERE author = 'agent:' || $_visitor || ':' || trim($agent));
