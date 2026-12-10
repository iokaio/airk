# SPDX-License-Identifier: Apache-2.0
import unittest
from fractions import Fraction

from grade_native_retrieval import evidence_recall


class SelectionTests(unittest.TestCase):
    def test_native_retrieval_cannot_credit_an_entire_paper_from_one_hit(self):
        task={'alternatives':[{'facts':[{'locations':[{'file':'paper','byte_start':0,'byte_end':10}]},{'locations':[{'file':'paper','byte_start':20,'byte_end':30}]}]}]}
        self.assertEqual(evidence_recall(task,[{'file':'paper','byte_start':0,'byte_end':10}]),(Fraction(1,2),0))

    def test_native_span_recall_cannot_join_different_original_alternatives(self):
        fact=lambda name:{'locations':[{'file':name,'byte_start':0,'byte_end':1}]}
        task={'alternatives':[{'facts':[fact('a'),fact('b')]},{'facts':[fact('c'),fact('d')]}]}
        spans=[{'file':name,'byte_start':0,'byte_end':1} for name in ('a','d')]
        self.assertEqual(evidence_recall(task,spans),(Fraction(1,2),0))



if __name__=='__main__':unittest.main()
