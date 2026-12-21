import type { ServerMetricsResponse } from '../api/types'

type TemporalStorm = NonNullable<
    ServerMetricsResponse['temporalStorm']
>['value']

export function isUpcomingStormImminent(storm: TemporalStorm): boolean {
    return storm.state === 'upcoming' && storm.days <= 0.1
}
