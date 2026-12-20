// The .ents files `encantis lsp` finds in the workspace's folders, and that
// it says where the listing is not all of them: a rename depends on it.

import { describe, expect, test } from 'bun:test'
import { mkdir, mkdtemp, rename, rm, symlink, unlink, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { sourceFiles } from './disk'
import { pathFor, uriOf } from './paths'

describe('the files encantis lsp finds', () => {
  async function workspace(files: string[]) {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-files-'))
    for (const file of files) {
      await mkdir(join(dir, file, '..'), { recursive: true })
      await writeFile(join(dir, file), 'export func f() -> u32 => 1\n')
    }
    return dir
  }
  const names = (uris: string[], dir: string) => uris.map((uri) => uri.slice(uriOf(dir).length + 1)).sort()

  test('the .ents files of the folders, but those of hidden folders and node_modules', async () => {
    const dir = await workspace(['a.ents', 'sub/b.ents', '.git/c.ents', 'node_modules/d/e.ents', 'notes.txt'])
    try {
      const found = await sourceFiles([pathToFileURL(dir).href])
      expect(names(found.uris, dir)).toEqual(['a.ents', 'sub/b.ents'])
      expect(found.incomplete).toBeUndefined()
    } finally {
      await rm(dir, { recursive: true })
    }
  })

  test('says where it could not look, and where it stopped', async () => {
    const dir = await workspace(['a.ents', 'b.ents', 'c.ents'])
    try {
      // A folder that is not there, and a file named as a folder, are read as
      // a folder the walk cannot read is: what is found is listed, and why it
      // is not all of it
      const missing = join(dir, 'gone')
      const unread = await sourceFiles([pathToFileURL(dir).href, pathToFileURL(missing).href])
      expect(names(unread.uris, dir)).toEqual(['a.ents', 'b.ents', 'c.ents'])
      // The folder by its path as the server names it (on Windows, with the
      // drive in lower case, as VS Code writes it)
      expect(unread.incomplete).toContain(`${pathFor(pathToFileURL(missing).href)} could not be read`)
      expect((await sourceFiles([pathToFileURL(join(dir, 'a.ents')).href])).incomplete).toContain('could not be read')
      // Past the limit the rest is not looked for
      const stopped = await sourceFiles([pathToFileURL(dir).href], 2)
      expect(stopped.uris).toHaveLength(2)
      expect(stopped.incomplete).toBe('there are more than 2 .ents files, and the rest were not looked for')
      expect((await sourceFiles([pathToFileURL(dir).href], 3)).incomplete).toBeUndefined()
      // A folder of another file system is not looked in
      expect((await sourceFiles(['vscode-vfs://github/o/r'])).incomplete).toContain('is not a folder')
    } finally {
      await rm(dir, { recursive: true })
    }
  })

  // Runs git in a folder, as no one in particular, and signs nothing
  const git = (dir: string, ...args: string[]) => {
    const run = Bun.spawnSync(['git', '-C', dir, '-c', 'user.name=t', '-c', 'user.email=t@example.com', '-c', 'commit.gpgsign=false', '-c', 'protocol.file.allow=always', ...args])
    expect(run.stderr.toString() + run.exitCode).toEndWith('0')
  }
  const listed = async (dir: string, folder = '.') => {
    const found = await sourceFiles([pathToFileURL(join(dir, folder)).href])
    expect(found.incomplete).toBeUndefined()
    return names(found.uris, dir)
  }

  test('in a repository, the files git has and the new ones it does not ignore (#742)', async () => {
    const dir = await workspace(['a.ents', 'gone.ents', 'sub/b.ents', 'sub/\u00fc x.ents', 'ignored/c.ents', 'ignored/deep/d.ents', 'kept.gen.ents', '.hidden/h.ents', 'node_modules/m.ents'])
    try {
      await writeFile(join(dir, '.gitignore'), 'ignored/\n*.gen.ents\n')
      const ALL = ['a.ents', 'gone.ents', 'ignored/c.ents', 'ignored/deep/d.ents', 'kept.gen.ents', 'sub/%C3%BC%20x.ents', 'sub/b.ents']
      expect(await listed(dir)).toEqual(ALL)
      git(dir, 'init', '-q')
      // (added though it is ignored, it is the repository's)
      git(dir, 'add', '-f', 'a.ents', 'gone.ents', 'kept.gen.ents', '.hidden/h.ents')
      await unlink(join(dir, 'gone.ents'))
      await symlink(join(dir, 'a.ents'), join(dir, 'link.ents')).catch(() => {})
      expect(await listed(dir)).toEqual(['a.ents', 'kept.gen.ents', 'sub/%C3%BC%20x.ents', 'sub/b.ents'])
      expect(await listed(dir, 'sub')).toEqual(['sub/%C3%BC%20x.ents', 'sub/b.ents'])
      // A folder that is itself ignored is looked in where it is asked for
      expect(await listed(dir, 'ignored')).toEqual(['ignored/c.ents', 'ignored/deep/d.ents'])
      const stopped = await sourceFiles([pathToFileURL(dir).href], 2)
      expect(stopped.uris).toHaveLength(2)
      expect(stopped.incomplete).toContain('more than 2')
      // What is no repository of git's is walked: its .git has nothing in it
      await rename(join(dir, '.git'), join(dir, '.was'))
      await mkdir(join(dir, '.git'))
      expect(await listed(dir)).toEqual(ALL.filter((name) => name !== 'gone.ents'))
      // ...or has a HEAD, and git refuses it
      await writeFile(join(dir, '.git/HEAD'), 'nothing git reads\n')
      expect(await listed(dir)).toEqual(ALL.filter((name) => name !== 'gone.ents'))
    } finally {
      await rm(dir, { recursive: true })
    }
  })

  test('the repositories in a folder list their own: clones, and submodules', async () => {
    const dir = await workspace(['one/a.ents', 'one/out/b.ents', 'one/clone/c.ents', 'one/clone/out/d.ents', 'two/e.ents'])
    try {
      for (const at of ['one/clone', 'two', 'one']) {
        await writeFile(join(dir, at, '.gitignore'), 'out/\n')
        git(join(dir, at), 'init', '-q')
        if (at === 'one') continue
        git(join(dir, at), 'add', '.')
        git(join(dir, at), 'commit', '-qm', 'all')
      }
      git(join(dir, 'one'), 'submodule', '--quiet', 'add', join(dir, 'two'), 'vendor/two')
      const ONE = ['one/a.ents', 'one/clone/c.ents', 'one/vendor/two/e.ents']
      expect(await listed(dir, 'one')).toEqual(ONE)
      expect(await listed(dir, 'one/vendor')).toEqual(['one/vendor/two/e.ents'])
      // The folder that holds them is no repository
      expect(await listed(dir)).toEqual([...ONE, 'two/e.ents'])
    } finally {
      await rm(dir, { recursive: true, force: true })
    }
  })

  test("a repository's configuration runs nothing, and a git hook's variables name no other", async () => {
    const dir = await workspace(['a.ents', 'out/b.ents'])
    const before = process.env.GIT_DIR
    try {
      await writeFile(join(dir, '.gitignore'), 'out/\n')
      git(dir, 'init', '-q')
      git(dir, 'config', 'core.fsmonitor', 'echo ran > ran.txt; false')
      process.env.GIT_DIR = join(dir, 'elsewhere')
      expect(await listed(dir)).toEqual(['a.ents'])
      expect(await Bun.file(join(dir, 'ran.txt')).exists()).toBe(false)
    } finally {
      if (before === undefined) delete process.env.GIT_DIR
      else process.env.GIT_DIR = before
      await rm(dir, { recursive: true })
    }
  })
})
