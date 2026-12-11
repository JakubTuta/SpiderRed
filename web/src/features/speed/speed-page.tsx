import { PageColumn, PageHeader } from '@/components/kit/surfaces'
import { Query } from '@/components/kit/states'
import { LiveSpeedCard } from '@/features/live/live-speed-card'
import { useNetwork } from '@/features/network/use-network'
import { QualityCard } from '@/features/quality/quality-card'
import { SpeedTestCard } from '@/features/speed-test/speed-test-card'

/** Speed and quality: how fast, how steady, and a speed test. */
export function SpeedPage() {
  const network = useNetwork()
  return (
    <PageColumn>
      <PageHeader title="Speed and quality" />
      <Query result={network}>{(summary) => <LiveSpeedCard network={summary} />}</Query>
      <QualityCard />
      <SpeedTestCard />
    </PageColumn>
  )
}
