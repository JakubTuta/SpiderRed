import { Query } from '@/components/kit/states'
import { PageColumn, PageHeader } from '@/components/kit/surfaces'
import { LiveSpeedCard } from '@/features/live/live-speed-card'
import { useNetwork } from '@/features/network/use-network'
import { QualityCards } from '@/features/quality/quality-cards'
import { SpeedTestCard } from '@/features/speed-test/speed-test-card'

/** Speed and quality: how fast, how steady, and a speed test. */
export function SpeedPage() {
  const network = useNetwork()
  return (
    <PageColumn>
      <PageHeader
        title="Speed and quality"
        subtitle="Is the problem in your home, or beyond your router?"
      />
      <Query result={network}>{(summary) => <LiveSpeedCard network={summary} />}</Query>
      <QualityCards />
      <SpeedTestCard />
    </PageColumn>
  )
}
