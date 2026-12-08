"use client"

import { Toggle as TogglePrimitive } from "@base-ui/react/toggle"
import { cva, type VariantProps } from "class-variance-authority"

import { cn } from "@/lib/utils"

/* "outline" is the segmented control: inside a ToggleGroup it sits in a
   2px-padded muted track (see toggle-group.tsx) and the pressed item is the
   crisp raised thumb, so its heights are the track's minus that padding. */
const toggleVariants = cva(
  "group/toggle inline-flex items-center justify-center gap-1.5 rounded-(--btn-radius) text-control font-medium tracking-control whitespace-nowrap transition-[transform,scale,background-color,border-color,color,box-shadow] duration-100 ease-out outline-none select-none hover:bg-(--btn-ghost-hover) hover:text-foreground focus-visible:z-10 focus-visible:outline-3 focus-visible:outline-offset-1 focus-visible:outline-(--btn-focus) focus-visible:outline-solid active:scale-[0.97] disabled:pointer-events-none disabled:opacity-45 aria-invalid:border-destructive aria-invalid:ring-destructive/20 aria-pressed:bg-(--btn-secondary-bg) data-[state=on]:bg-(--btn-secondary-bg) dark:aria-invalid:ring-destructive/40 [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg]:[stroke-width:1.75] [&_svg:not([class*='size-'])]:size-4",
  {
    variants: {
      variant: {
        default: "bg-transparent",
        outline:
          "rounded-[calc(var(--btn-radius)-2px)] bg-transparent px-3 text-(--seg-fg) hover:bg-transparent aria-pressed:bg-(--seg-on-bg) aria-pressed:text-foreground aria-pressed:shadow-(--seg-on-shadow) data-[state=on]:bg-(--seg-on-bg)",
      },
      size: {
        default:
          "h-8 min-w-8 px-2.5 has-data-[icon=inline-end]:pr-2 has-data-[icon=inline-start]:pl-2",
        sm: "h-7 min-w-7 px-2.5 has-data-[icon=inline-end]:pr-1.5 has-data-[icon=inline-start]:pl-1.5 [&_svg:not([class*='size-'])]:size-3.5",
        lg: "h-9 min-w-9 px-2.5 has-data-[icon=inline-end]:pr-2 has-data-[icon=inline-start]:pl-2",
      },
    },
    compoundVariants: [
      { variant: "outline", size: "default", className: "h-7 px-3" },
      { variant: "outline", size: "sm", className: "h-6 min-w-13 px-3" },
      { variant: "outline", size: "lg", className: "h-8 px-3" },
    ],
    defaultVariants: {
      variant: "default",
      size: "default",
    },
  }
)

function Toggle({
  className,
  variant = "default",
  size = "default",
  ...props
}: TogglePrimitive.Props & VariantProps<typeof toggleVariants>) {
  return (
    <TogglePrimitive
      data-slot="toggle"
      className={cn(toggleVariants({ variant, size, className }))}
      {...props}
    />
  )
}

export { Toggle, toggleVariants }
