// Says which ways the part of a turn's page under the pointer can still scroll, so that the wheel goes on to the
// conversation where the page has no further to go (a frame's scroll chains to the page around it in Electron).
(() => {
  const handler = window.webkit?.messageHandlers?.locustLog
  if (handler === undefined) return
  let last = ''
  const room = (from) => {
    let up = false
    let down = false
    const root = document.scrollingElement
    for (let at = from; at instanceof Element; at = at.parentElement) {
      if (at !== root) {
        const flow = getComputedStyle(at).overflowY
        if (flow !== 'auto' && flow !== 'scroll') continue
      }
      up ||= at.scrollTop > 0
      down ||= at.scrollTop + at.clientHeight < at.scrollHeight - 1
    }
    return [up, down]
  }
  const say = (ways) => {
    const words = JSON.stringify({ kind: 'wheel', up: ways[0], down: ways[1] })
    if (words !== last) handler.postMessage((last = words))
  }
  let under = null
  const look = () => say(room(under?.isConnected ? under : document.scrollingElement))
  addEventListener('mouseover', (event) => { under = event.target; look() }, { passive: true })
  // While part of the page is seen in a still picture, that has to follow (core `page_still`).
  let telling = 0
  const scrolled = () => {
    look()
    telling ||= setTimeout(() => {
      telling = 0
      handler.postMessage(JSON.stringify({ kind: 'scrolled' }))
    }, 100)
  }
  addEventListener('scroll', scrolled, { capture: true, passive: true })
  addEventListener('resize', look, { passive: true })
  addEventListener('load', look)
  // A page that uses the wheel itself (a map, a canvas) keeps it, as a frame that prevents it does. Asked once the
  // page's own listeners have run.
  addEventListener('wheel', (event) => {
    under = event.target
    setTimeout(() => event.defaultPrevented ? say([true, true]) : look())
  }, { passive: true })
})()
