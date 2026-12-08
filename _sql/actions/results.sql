-- Every vote, for the owner and their coding agent (agent.mjs --sql encantis results '{}').
-- @owner
SELECT poll, choice, comment, name, owner, report, at FROM votes ORDER BY poll, owner DESC, at;
