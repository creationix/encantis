// The sidebars of a prose page (/_layout.html): "Contents" on the left and "On this page"
// on the right, both following the reader as they scroll.
//
// In the guide the contents are its chapters, in order, with links to the previous and
// next chapter at the end; on any other page they are the page's own sections (h2), and
// "On this page" lists the parts (h3) of the section being read.

export const GUIDE = [
  ['/learn/', 'Introduction'],
  ['/learn/first-program.md', 'A first program'],
  ['/learn/values.md', 'Values and types'],
  ['/learn/control-flow.md', 'Control flow'],
  ['/learn/functions.md', 'Functions'],
  ['/learn/memory.md', 'Memory, pointers and slices'],
  ['/learn/structs.md', 'Structs, tuples and enums'],
  ['/learn/comptime.md', 'Comptime'],
  ['/learn/modules.md', 'Modules and the host'],
  ['/learn/testing.md', 'Testing and tools'],
  ['/learn/wasm.md', 'Appendix: Encantis and wasm'],
]

const article = document.querySelector('.doc > article')
const contents = document.querySelector('.doc .contents nav')
const outline = document.querySelector('.doc .outline nav')
// A page may be reached by its clean URL (/learn/structs) or with its extension
const path = location.pathname.replace(/\.html$/, '.md').replace(/\/(?![^/]*\.md$)([^/]+)$/, '/$1.md').replace(/\/index\.md$/, '/')

const link = (href, text, cls = '') => {
  const li = document.createElement('li')
  if (cls) li.className = cls
  const a = document.createElement('a')
  a.href = href
  a.textContent = text
  li.append(a)
  return li
}
const list = (items) => {
  const ol = document.createElement('ol')
  ol.append(...items)
  return ol
}
const title = (h) => h.textContent.replace(/^#\s*/, '').trim()

// The current section of the site, in the header
for (const a of document.querySelectorAll('.site-nav a')) {
  const section = new URL(a.href).pathname
  if (section !== '/' && path.startsWith(section.replace(/[^/]*$/, ''))) a.setAttribute('aria-current', 'page')
}

// A link to each heading, shown on hover
for (const h of article.querySelectorAll('h2[id], h3[id], h4[id]')) {
  const a = document.createElement('a')
  a.className = 'anchor'
  a.href = `#${h.id}`
  a.textContent = '#'
  a.setAttribute('aria-hidden', 'true')
  h.prepend(a)
}

// A link written with the id GitHub gives a heading ("a--b" for "A & B") goes to the heading here ("a-b")
for (const a of article.querySelectorAll('a[href^="#"]:not(.anchor)')) {
  const id = decodeURIComponent(a.hash.slice(1))
  const here = id.replace(/-{2,}/g, '-')
  if (here !== id && !document.getElementById(id) && document.getElementById(here)) a.hash = here
}

const h2s = [...article.querySelectorAll('h2[id]')]
const chapter = GUIDE.findIndex(([href]) => href === path)

// Elsewhere the contents are the page's sections, which revision writes ({{toc}}).
if (chapter >= 0) {
  contents.replaceChildren(list(GUIDE.map(([href, text], i) => {
    const li = link(href, `${i === 0 ? '' : `${i}. `}${text}`)
    if (i === chapter) li.firstChild.classList.add('here')
    return li
  })))
  outline.append(list(h2s.map((h) => link(`#${h.id}`, title(h)))))
  const pager = document.createElement('nav')
  pager.className = 'pager'
  const [prev, next] = [GUIDE[chapter - 1], GUIDE[chapter + 1]]
  if (prev) pager.insertAdjacentHTML('beforeend', `<a class="prev" href="${prev[0]}"><small>Previous</small>${prev[1]}</a>`)
  if (next) pager.insertAdjacentHTML('beforeend', `<a class="next" href="${next[0]}"><small>Next</small>${next[1]}</a>`)
  article.append(pager)
}

// The section being read: the last heading above the top of the window
function follow() {
  const top = 90
  let current = null
  for (const h of h2s) if (h.getBoundingClientRect().top < top) current = h
  for (const a of document.querySelectorAll('.doc aside a.here')) if (chapter < 0 || a.closest('.outline')) a.classList.remove('here')
  if (chapter >= 0) {
    if (current) outline.querySelector(`a[href="#${CSS.escape(current.id)}"]`)?.classList.add('here')
    return
  }
  if (current) contents.querySelector(`a[href="#${CSS.escape(current.id)}"]`)?.classList.add('here')
  // The parts of the current section
  const parts = []
  for (let el = current?.nextElementSibling; el && el.tagName !== 'H2'; el = el.nextElementSibling) {
    if (el.tagName === 'H3' && el.id) parts.push(el)
  }
  const key = current?.id ?? ''
  if (outline.dataset.section !== key) {
    outline.dataset.section = key
    outline.replaceChildren(list(parts.map((h) => link(`#${h.id}`, title(h)))))
    outline.parentElement.hidden = parts.length === 0
  }
  let part = null
  for (const h of parts) if (h.getBoundingClientRect().top < top) part = h
  if (part) outline.querySelector(`a[href="#${CSS.escape(part.id)}"]`)?.classList.add('here')
}
let pending = false
addEventListener('scroll', () => {
  if (pending) return
  pending = true
  requestAnimationFrame(() => {
    pending = false
    follow()
  })
}, { passive: true })
follow()

// On a phone the contents start folded. Beside the page they are always open: there the
// label can't be clicked, so a window made wider would otherwise keep them folded for good.
const narrow = matchMedia('(max-width: 860px)')
const fold = () => { document.querySelector('.doc .contents details').open = !narrow.matches }
narrow.addEventListener('change', fold)
fold()
