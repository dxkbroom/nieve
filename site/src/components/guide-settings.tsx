import { Select } from '@base-ui/react/select';
import { Slider } from '@base-ui/react/slider';
import { buttonVariants } from 'fumadocs-ui/components/ui/button';
import { Check, ChevronDown } from 'lucide-react';
import { domains, verbosityLevels, type Domain, type Verbosity } from '../../content/guides/model';

interface GuideSettingsProps {
  domain: Domain;
  verbosity: Verbosity;
  onDomainChange: (domain: Domain) => void;
  onVerbosityChange: (verbosity: Verbosity) => void;
}

export function GuideSettings({ domain, verbosity, onDomainChange, onVerbosityChange }: GuideSettingsProps) {
  return (
    <div className="grid items-start gap-4 rounded-xl border bg-fd-card p-4 sm:grid-cols-2">
      <Slider.Root
        min={0}
        max={verbosityLevels.length - 1}
        step={1}
        value={verbosityLevels.indexOf(verbosity)}
        onValueChange={(value) => onVerbosityChange(verbosityLevels[value])}
      >
        <div className="flex items-baseline justify-between gap-2">
          <Slider.Label className="text-sm font-medium">Verbosity</Slider.Label>
          <Slider.Value className="text-sm text-fd-muted-foreground">{() => verbosity}</Slider.Value>
        </div>
        <Slider.Control className="flex min-h-9 cursor-pointer touch-none items-center px-1.5">
          <Slider.Track className="h-1.5 w-full rounded-full bg-fd-accent">
            <Slider.Indicator className="rounded-full bg-fd-primary" />
            <Slider.Thumb
              getAriaValueText={(_, value) => verbosityLevels[value]}
              className="size-4 rounded-full border border-fd-primary bg-fd-background shadow-sm has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-fd-ring has-[:focus-visible]:ring-offset-2 has-[:focus-visible]:ring-offset-fd-background"
            />
          </Slider.Track>
        </Slider.Control>
        <div aria-hidden className="flex justify-between text-xs text-fd-muted-foreground">
          {verbosityLevels.map((level) => <span key={level}>{level}</span>)}
        </div>
      </Slider.Root>

      <Select.Root<Domain>
        items={domains}
        value={domain}
        onValueChange={(value) => {
          if (value !== null) onDomainChange(value);
        }}
      >
        <div>
          <Select.Label className="text-sm font-medium">Example domain</Select.Label>
          <Select.Trigger className={buttonVariants({ variant: 'outline', className: 'mt-2 w-full gap-2 bg-fd-background px-3' })}>
            <Select.Value className="flex-1 text-start" />
            <Select.Icon className="shrink-0 text-fd-muted-foreground">
              <ChevronDown aria-hidden className="size-4" />
            </Select.Icon>
          </Select.Trigger>
        </div>
        <Select.Portal>
          <Select.Positioner alignItemWithTrigger={false} align="start" sideOffset={4} className="z-50">
            <Select.Popup className="w-(--anchor-width) rounded-lg border bg-fd-popover p-1 text-sm text-fd-popover-foreground shadow-lg">
              <Select.List className="max-h-(--available-height) overflow-auto">
                {Object.entries(domains).map(([value, label]) => (
                  <Select.Item key={value} value={value} className="flex min-h-9 cursor-pointer items-center gap-2 rounded-md px-2 outline-hidden data-highlighted:bg-fd-accent data-highlighted:text-fd-accent-foreground">
                    <Select.ItemText className="flex-1">{label}</Select.ItemText>
                    <Select.ItemIndicator><Check aria-hidden className="size-4" /></Select.ItemIndicator>
                  </Select.Item>
                ))}
              </Select.List>
            </Select.Popup>
          </Select.Positioner>
        </Select.Portal>
      </Select.Root>
    </div>
  );
}
