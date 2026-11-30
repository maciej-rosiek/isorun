import { describe, expect, it } from 'vitest'
import { channelView, type ChannelFacts, type EngineInfo } from './channels'

function info(channel: string, commit: string, version: string): EngineInfo {
  return {
    channel,
    commit,
    build: `${commit}-r`,
    version,
    stamp: '1',
    gamedata: commit,
    files: [
      [`builds/${commit}-r/crawl.wasm`, 300],
      [`gamedata/${commit}/enums.js`, 20],
    ],
  }
}

const facts = (f: Partial<ChannelFacts>): ChannelFacts => ({
  channel: 'trunk',
  published: null,
  kept: null,
  appKept: true,
  progress: null,
  error: null,
  downloadable: true,
  ...f,
})

const old = info('trunk', 'a1', '0.35-a0-10-ga1')
const nightly = info('trunk', 'b2', '0.35-a0-11-gb2')

describe('channelView', () => {
  it('leaves out a channel neither published nor kept', () => {
    expect(channelView(facts({}))).toBeNull()
  })

  it('plays a published build from the network, with its download offered', () => {
    const v = channelView(facts({ published: nightly }))
    expect(v?.plays).toEqual({ build: 'b2-r', gamedata: 'b2', version: '0.35-a0-11-gb2', saveDir: '/crawl-trunk' })
    expect(v?.update?.build).toBe('b2-r')
    expect(v?.size).toBe(320)
    expect(v?.kept).toBe(false)
  })

  it('plays the kept build while a newer one is published, offering it as an update', () => {
    const v = channelView(facts({ published: nightly, kept: old }))
    expect(v?.plays?.build).toBe('a1-r')
    expect(v?.update?.build).toBe('b2-r')
    expect(v?.kept).toBe(true)
  })

  it('has no update when the kept build is the published one, or nothing is published', () => {
    expect(channelView(facts({ published: old, kept: old }))?.update).toBeNull()
    const offline = channelView(facts({ kept: old }))
    expect(offline?.plays?.build).toBe('a1-r')
    expect(offline?.update).toBeNull()
    expect(offline?.size).toBe(0)
  })

  it('is not kept while the app itself is not', () => {
    expect(channelView(facts({ kept: old, appKept: false }))?.kept).toBe(false)
  })

  it('plays stable in its release slot', () => {
    expect(channelView(facts({ channel: 'stable', published: info('stable', 'c3', '0.34.1-4-gc3') }))?.plays?.saveDir).toBe('/crawl-0.34')
  })
})
