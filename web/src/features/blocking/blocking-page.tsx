import { AdBlockerCard } from '@/features/ad-blocker/ad-blocker-card'
import { WhyBlocked } from '@/features/ad-blocker/why-blocked'
import { NameServerCard } from '@/features/lookups/name-server-card'
import { PageColumn, PageHeader } from '@/components/kit/surfaces'
import { Query } from '@/components/kit/states'

import { BlockListsCard } from './block-lists-card'
import { ChangesCard } from './changes-card'
import { RulesCard } from './rules-card'
import { StateCard } from './state-card'
import { useBlockLists } from './use-block-lists'
import { useBlocking, useRules } from './use-blocking'

/**
 * Everything about stopping programs, devices and websites: how it is going, the ad blocker, the
 * rules, the block lists, the home name server that website rules and lists need, and what
 * changed (ADR-030, ADR-032, ADR-033, ADR-034, ADR-045).
 */
export function BlockingPage() {
  const status = useBlocking()
  const rules = useRules()
  const lists = useBlockLists()

  return (
    <PageColumn>
      <PageHeader
        title="Blocking"
        subtitle="Nothing is stopped unless you ask. Every rule can watch first, and you can pause or undo any time."
      />
      <Query result={status}>
        {(current) => (
          <>
            <StateCard status={current} rules={rules.data ?? []} lists={lists.data ?? []} />
            <AdBlockerCard status={current} />
            <Query result={rules}>{(all) => <RulesCard rules={all} status={current} />}</Query>
            <WhyBlocked status={current} />
            <BlockListsCard status={current} />
            <NameServerCard />
            <ChangesCard status={current} />
          </>
        )}
      </Query>
    </PageColumn>
  )
}
