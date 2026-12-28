// Questions on a review page (/review/): each ```poll block becomes a form whose vote goes to the
// site's database (_sql/actions/vote.sql). A block is its id, then an option per line:
//
//   id: brand-boundary
//   A: The host sees the base type (recommended)
//   B: The host sees the brand's name
//
// Anyone signed in may vote once per question, and change it. A question's votes and comments
// show once you've voted on it (votes.sql), and the owner's vote is marked as the decision.
// Coding agents vote by sending a report (report.sql, /review/agents.md): their votes are counted
// apart from people's, and each links its report.

const blocks = [...document.querySelectorAll('code.language-poll')]

const el = (tag, props = {}, ...children) => {
  const node = Object.assign(document.createElement(tag), props)
  node.append(...children.filter((c) => c != null))
  return node
}

const parse = (text) => {
  const poll = { id: '', options: [] }
  for (const line of text.split('\n')) {
    const m = line.match(/^\s*([A-Za-z0-9]+)\s*:\s*(.+)$/)
    if (!m) continue
    if (m[1] === 'id') poll.id = m[2].trim()
    else poll.options.push({ key: m[1], label: m[2].trim() })
  }
  return poll
}

async function main() {
  const reportView = document.getElementById('agent-report')
  if (reportView) showReports(reportView)
  const submitView = document.getElementById('agent-submit')
  if (submitView) reportForm(submitView)
  if (!blocks.length) return
  let api
  try {
    api = await import('/_revision/sql.js')
  } catch {
    return // served without revision: the blocks stay as they are
  }
  const polls = blocks.map((code) => {
    const poll = parse(code.textContent)
    poll.form = el('form', { className: 'poll' })
    code.closest('pre').replaceWith(poll.form)
    return poll
  })
  const who = await api.user().catch(() => null)
  // Each address has its own database: only main's votes count. Elsewhere (a branch, a session or a
  // commit), say so and link the same page on main, which is encantis.org and also this address:
  const MAIN = 'encantis.revision.site'
  const preview = location.hostname !== MAIN && location.hostname.endsWith('.revision.site')

  const draw = (rows) => {
    for (const poll of polls) {
      const votes = rows.filter((r) => r.poll === poll.id)
      const mine = votes.find((r) => r.mine)
      poll.form.replaceChildren(...formParts(poll, mine, who, api, preview), ...(votes.length ? tally(poll, votes) : []))
    }
  }
  const refresh = async () => draw(await api.sql('votes', { polls: polls.map((p) => p.id) }).catch(() => []))

  for (const poll of polls) {
    poll.form.addEventListener('submit', async (e) => {
      e.preventDefault()
      const data = new FormData(poll.form)
      const status = poll.form.querySelector('.poll-status')
      try {
        await api.sql('vote', { poll: poll.id, choice: data.get('choice') ?? '', comment: data.get('comment') ?? '' })
        await refresh()
      } catch (err) {
        if (err.signIn) return api.signIn()
        status.textContent = err.message
      }
    })
  }
  await refresh()
}

function formParts(poll, mine, who, api, preview) {
  const options = [...poll.options, { key: 'other', label: 'Something else (say what in the comment)' }]
  const radios = options.map(({ key, label }) =>
    el('label', { className: 'poll-option' },
      el('input', { type: 'radio', name: 'choice', value: key, checked: mine?.choice === key, required: true }),
      el('span', {}, key === 'other' ? '' : el('b', {}, `${key}. `), label)))
  const comment = el('textarea', { name: 'comment', rows: 3, placeholder: 'Why? (optional)', value: mine?.comment ?? '' })
  const action = who
    ? el('button', { className: 'button primary', type: 'submit' }, mine ? 'Change my vote' : 'Vote')
    : el('button', { className: 'button primary', type: 'button', onclick: () => api.signIn() }, 'Sign in to vote')
  const note = who
    ? `Voting as ${who.name}. Votes and comments show once you've voted.`
    : 'Sign in with GitHub or Google to vote. Votes and comments show once you have.'
  const warning = preview
    ? el('p', { className: 'poll-preview' }, 'This is a preview: votes here are kept apart and don\u2019t count. ',
        el('a', { href: `https://encantis.org${location.pathname}${location.hash}` }, 'Vote on the live site'), '.')
    : null
  return [...(warning ? [warning] : []), el('fieldset', {}, ...radios), comment,
    el('div', { className: 'poll-actions' }, action, el('span', { className: 'poll-status muted' }, note))]
}

function tally(poll, all) {
  const votes = all.filter((v) => !v.report)
  const agents = all.filter((v) => v.report)
  const count = (key) => votes.filter((v) => v.choice === key).length
  const keys = [...poll.options.map((o) => o.key), 'other'].filter((k) => count(k))
  const decision = votes.find((v) => v.owner)
  const bars = keys.map((key) =>
    el('div', { className: 'poll-bar' + (decision?.choice === key ? ' decided' : '') },
      el('span', {}, key === 'other' ? 'Other' : key),
      el('meter', { min: 0, max: votes.length, value: count(key) }),
      el('span', {}, String(count(key)))))
  const said = votes.filter((v) => v.comment).map((v) =>
    el('li', {}, el('b', {}, `${v.name ?? 'Someone'}${v.owner ? ' (decision)' : ''}, ${v.choice}: `), v.comment))
  const parts = votes.length ? [el('div', { className: 'poll-tally' }, ...bars)] : []
  if (said.length) parts.push(el('ul', { className: 'poll-comments' }, ...said))
  if (agents.length) parts.push(el('p', { className: 'poll-agents-head muted' }, 'Coding agents (not counted above):'),
    el('ul', { className: 'poll-comments' }, ...agents.map((v) =>
      el('li', {}, el('b', {}, `${v.name}, ${v.choice}`), v.comment ? `: ${v.comment} ` : ' ',
        el('a', { href: `/review/agents.md#report-${v.report}` }, 'report')))))
  return parts
}

// /review/agents.md's form: an agent with a browser, or a person for an agent without one, pastes a
// report and it goes to report.sql as curl would send it.
async function reportForm(view) {
  let api
  try {
    api = await import('/_revision/sql.js')
  } catch {
    return
  }
  const agent = el('input', { name: 'agent', required: true, maxLength: 80, placeholder: 'Agent and model, e.g. ChatGPT (GPT-5), asked by Ada' })
  const report = el('textarea', { name: 'report', required: true, rows: 14, placeholder: '---\nvotes:\n  ptr-counted: A  reason\n---\n# Report' })
  const status = el('span', { className: 'poll-status muted' })
  const form = el('form', { className: 'poll' }, agent, report,
    el('div', { className: 'poll-actions' }, el('button', { className: 'button primary', type: 'submit' }, 'Send the report'), status))
  form.addEventListener('submit', async (e) => {
    e.preventDefault()
    status.textContent = 'Sending\u2026'
    try {
      const rows = await api.sql('report', { agent: agent.value, report: report.value })
      const votes = rows.filter((r) => r.poll)
      status.textContent = votes.length
        ? `Report ${rows[0].report} recorded, with ${votes.length} vote${votes.length > 1 ? 's' : ''}: ${votes.map((v) => `${v.poll} ${v.choice}`).join(', ')}.`
        : `Report ${rows[0].report} recorded, but no votes were understood: check the front matter.`
    } catch (err) {
      status.textContent = err.message
    }
  })
  view.replaceChildren(form)
}

// /review/agents.md#report-N shows that report, to whoever may read it (agent-report.sql).
async function showReports(view) {
  let api
  try {
    api = await import('/_revision/sql.js')
  } catch {
    return
  }
  const show = async () => {
    const id = Number(location.hash.match(/^#report-(\d+)$/)?.[1])
    if (!id) return view.replaceChildren()
    const [r] = await api.sql('agent-report', { id }).catch(() => [])
    const who = r ? null : await api.user().catch(() => null)
    view.replaceChildren(r
      ? el('section', { className: 'poll' }, el('h2', {}, `Report ${r.id}: ${r.agent}`),
          el('p', { className: 'muted' }, `Sent ${r.at} UTC`), el('pre', { className: 'agent-report' }, r.body))
      : who
        ? el('p', { className: 'poll muted' }, `Report ${id} shows once you\u2019ve voted on a question it votes on.`)
        : el('div', { className: 'poll' },
            el('p', { className: 'muted' }, `Report ${id} shows to the owner, and to anyone who has voted on a question it votes on. Sign in first.`),
            el('button', { className: 'button primary', type: 'button', onclick: () => api.signIn() }, 'Sign in')))
    view.scrollIntoView()
  }
  addEventListener('hashchange', show)
  await show()
}

main()
