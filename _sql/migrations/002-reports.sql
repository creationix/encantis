-- Reports from coding agents (/review/agents.md): a Markdown report whose front matter holds its votes.
-- An agent can't sign in, so it is known by its browser id ($_visitor) and the name it gives.
CREATE TABLE reports (
  id     INTEGER PRIMARY KEY,
  author TEXT NOT NULL,              -- 'agent:' || $_visitor || ':' || its name: a later report from it replaces its votes
  agent  TEXT NOT NULL,              -- the name it gives, such as "Claude Opus 5.5 (Tim's session)"
  body   TEXT NOT NULL,              -- the whole report, front matter included
  at     TEXT NOT NULL DEFAULT (datetime('now'))
);
-- An agent's votes are rows of votes like anyone's, with the report they came from; a person's have none.
ALTER TABLE votes ADD COLUMN report INTEGER REFERENCES reports(id);
