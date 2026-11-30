<!-- SPDX-License-Identifier: Apache-2.0 -->
# Receipt fixtures

The tests give Cargo/libtest captures to the Core parser and check cache and delivery decisions independently. They cover the observed invocation only. The runtime module scopes observations to the authorized working directory and uses the ordinary hook budget before returning an addition.

Run them with the Nextest selector `test(agent_hooks::receipts)` in `airk-service`. The CLI's `agent_hooks` integration separately exercises settings and the instance fence.
