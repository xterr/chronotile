import { Button as ButtonPrimitive } from "@base-ui/react/button"
import { cva, type VariantProps } from "class-variance-authority"

import { cn } from "@/lib/utils"

/* "Precision" controls: colours, hairlines and radii come from the --btn-*
   tokens in index.css. Hairlines are box-shadows, so the transparent border
   only keeps aria-invalid working; the focus ring is an outline with a 2px
   gap, which follows the radius and never fights the variant's shadow. */
const buttonVariants = cva(
  "group/button inline-flex shrink-0 items-center justify-center rounded-(--btn-radius) border border-transparent text-control font-medium tracking-control whitespace-nowrap transition-[transform,scale,background-color,border-color,color,box-shadow] duration-100 ease-out outline-none select-none focus-visible:outline-3 focus-visible:outline-offset-1 focus-visible:outline-(--btn-focus) focus-visible:outline-solid active:not-aria-[haspopup]:scale-[0.97] disabled:pointer-events-none disabled:opacity-45 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40 [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg]:[stroke-width:1.75] [&_svg:not([class*='size-'])]:size-4",
  {
    variants: {
      variant: {
        default:
          "bg-(--btn-primary-bg) text-(--btn-primary-fg) shadow-(--btn-primary-shadow) hover:bg-(--btn-primary-hover) active:bg-(--btn-primary-press) aria-expanded:bg-(--btn-primary-press)",
        outline:
          "bg-(--btn-outline-bg) text-foreground shadow-(--btn-outline-shadow) hover:bg-(--btn-outline-hover) active:bg-(--btn-outline-press) aria-expanded:bg-(--btn-outline-press)",
        secondary:
          "bg-(--btn-secondary-bg) text-foreground hover:bg-(--btn-secondary-hover) active:bg-(--btn-secondary-press) aria-expanded:bg-(--btn-secondary-press)",
        ghost:
          "text-(--btn-ghost-fg) hover:bg-(--btn-ghost-hover) hover:text-foreground active:bg-(--btn-ghost-press) aria-expanded:bg-(--btn-ghost-press) aria-expanded:text-foreground",
        destructive:
          "bg-(--btn-danger-bg) text-destructive shadow-(--btn-danger-shadow) hover:bg-(--btn-danger-hover) focus-visible:outline-destructive/60 active:bg-(--btn-danger-press)",
        link: "text-primary underline-offset-4 hover:underline",
      },
      size: {
        default:
          "h-8 gap-1.5 px-3 has-data-[icon=inline-end]:pr-2.5 has-data-[icon=inline-start]:pl-2.5",
        xs: "h-6 gap-1 rounded-(--btn-radius-xs) px-2 text-xs in-data-[slot=button-group]:rounded-(--btn-radius) has-data-[icon=inline-end]:pr-1.5 has-data-[icon=inline-start]:pl-1.5 [&_svg:not([class*='size-'])]:size-3",
        sm: "h-7 gap-1.5 px-2.5 has-data-[icon=inline-end]:pr-1.5 has-data-[icon=inline-start]:pl-1.5 has-[>svg:first-child]:pl-2 [&_svg:not([class*='size-'])]:size-3.5",
        lg: "h-9 gap-1.5 px-3 has-data-[icon=inline-end]:pr-2.5 has-data-[icon=inline-start]:pl-2.5",
        icon: "size-8",
        "icon-xs":
          "size-6 rounded-(--btn-radius-xs) in-data-[slot=button-group]:rounded-(--btn-radius) [&_svg:not([class*='size-'])]:size-3",
        "icon-sm": "size-7",
        "icon-lg": "size-9",
      },
    },
    defaultVariants: {
      variant: "default",
      size: "default",
    },
  }
)

function Button({
  className,
  variant = "default",
  size = "default",
  ...props
}: ButtonPrimitive.Props & VariantProps<typeof buttonVariants>) {
  return (
    <ButtonPrimitive
      data-slot="button"
      className={cn(buttonVariants({ variant, size, className }))}
      {...props}
    />
  )
}

export { Button, buttonVariants }
