# SPDX-License-Identifier: Apache-2.0
"""Grade original evidence spans and summarize paired trials."""
from fractions import Fraction

from goal_rubric import covered_location

def evidence_recall(task,spans):
    alternatives=[]
    for alternative in task['alternatives']:
        facts=alternative['facts']
        count=sum(any(covered_location(location,spans) for location in fact['locations']) for fact in facts)
        alternatives.append(Fraction(count,len(facts)) if facts else Fraction(0))
    best=max(alternatives,default=Fraction(0))
    return best,int(best==1)


def cluster_interval(values,clusters):
    import numpy as np
    groups=sorted(set(clusters));sums=np.asarray([sum(value for value,group in zip(values,clusters) if group==key) for key in groups],dtype=np.float64)
    counts=np.asarray([sum(group==key for group in clusters) for key in groups],dtype=np.float64)
    choices=np.random.default_rng(1908).integers(0,len(groups),size=(10000,len(groups)))
    samples=sums[choices].sum(axis=1)/counts[choices].sum(axis=1)
    return [float(value) for value in np.quantile(samples,[.025,.975])]
