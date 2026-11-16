import { useTranslation } from 'react-i18next'

import { CHANNELS, type Channel } from '../../lib/channels'
import { Chip } from '../ui/Chip'
import { SelectListbox } from '../ui/SelectListbox'

/** Green "Recommended" for stable, amber "Experimental" otherwise; the
 *  label text is localized, the channel name is not. */
function ChannelChip({ channel }: { channel: Channel }) {
    const { t } = useTranslation()
    const recommended = channel === 'stable'
    return (
        <Chip tone={recommended ? 'success' : 'warning'}>
            {t(
                recommended
                    ? 'config.badgeRecommended'
                    : 'config.badgeExperimental'
            )}
        </Chip>
    )
}

function ChannelRow({ channel }: { channel: Channel }) {
    return (
        <span className="flex w-full min-w-0 items-center justify-between gap-2">
            <span className="truncate">{channel}</span>
            <ChannelChip channel={channel} />
        </span>
    )
}

/** Channel picker: custom listbox (native options cannot carry the colored
 *  chip). Options show the raw slug plus its release-stage chip. */
export function ChannelSelect({
    value,
    onChange,
    ariaLabel,
}: {
    value: Channel
    onChange: (channel: Channel) => void
    ariaLabel: string
}) {
    return (
        <SelectListbox
            id="channel-select"
            ariaLabel={ariaLabel}
            value={value}
            options={CHANNELS.map((channel) => ({
                value: channel,
                content: <ChannelRow channel={channel} />,
            }))}
            onChange={onChange}
            triggerClassName="flex w-full items-center gap-2 rounded-md border bg-bg px-3 py-2 text-sm outline-none hover:bg-surface-hover focus:border-accent"
            listClassName="absolute z-20 mt-1 w-full overflow-hidden rounded-md border bg-surface py-1 shadow-md"
        />
    )
}
