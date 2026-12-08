import { useLayoutEffect, useRef } from "react"

/** A pressed toggle, or a non-toggle segment that marks itself active. */
const ACTIVE_SEGMENT = '[aria-pressed="true"], [data-segment-active]'

/**
 * The sliding selection of a segmented control. It measures the active
 * segment inside its parent (which must be positioned) and springs there on
 * the compositor; reduced motion makes the move instant. The first placement
 * is never animated.
 */
export function SegmentThumb({ activeKey }: { activeKey: string }) {
  const ref = useRef<HTMLSpanElement>(null)

  useLayoutEffect(() => {
    const thumb = ref.current
    const track = thumb?.parentElement
    if (!thumb || !track) return
    const place = () => {
      const active = track.querySelector<HTMLElement>(ACTIVE_SEGMENT)
      thumb.style.opacity = active ? "1" : "0"
      if (!active) return
      thumb.style.width = `${active.offsetWidth}px`
      thumb.style.transform = `translateX(${active.offsetLeft}px)`
    }
    place()
    const frame = requestAnimationFrame(() => {
      thumb.dataset.placed = ""
    })
    // Labels change width (custom dates) and the font loads late.
    const observer = new ResizeObserver(place)
    observer.observe(track)
    return () => {
      cancelAnimationFrame(frame)
      observer.disconnect()
    }
  }, [activeKey])

  return (
    <span
      ref={ref}
      aria-hidden
      data-slot="segment-thumb"
      className="pointer-events-none absolute inset-y-0.5 left-0 rounded-[calc(var(--btn-radius)-2px)] bg-(--seg-on-bg) opacity-0 shadow-(--seg-on-shadow) data-placed:transition-[transform,width] data-placed:duration-(--duration-spring) data-placed:ease-spring"
    />
  )
}
