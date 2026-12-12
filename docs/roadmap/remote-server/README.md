# AIRK Remote Server

A proposal for after 1.9: an AIRK server that keeps indexes current for a team's git repositories and chosen branches. It serves them read-only to local AIRK services, and offers a web interface for management, search and AI chat about indexed evidence. **Nothing in this folder is built or approved for 1.9.** The owner approves each phase before work starts.

## Files

| File | What it is |
| --- | --- |
| [remote-server.md](remote-server.md) | The architecture proposal. It compares options for the server, retrieval engines, APIs, local-service integration, chat, web UI, identity (Entra ID and username/password) and operations, then gives a phased plan, the risks, open questions and a recommendation. |
| [remote-server-extended.md](remote-server-extended.md) | The enterprise proposal, converted to Markdown. It assesses the architecture proposal for enterprise use and proposes the changes to make before a shared pilot, a delivery program, qualification criteria and capacity estimates. |
| [remote-server-enterprise-proposal.docx](remote-server-enterprise-proposal.docx) | The original enterprise proposal in Word, with the same content as the extended Markdown. |
| [remote-server-enterprise-proposal.pdf](remote-server-enterprise-proposal.pdf) | The same enterprise proposal as a PDF. |
| [remote-server-workflow.png](remote-server-workflow.png) | Diagram of the Remote Server workflow, used in the extended proposal. |
| [enterprise-evidence-federation-workflows.png](enterprise-evidence-federation-workflows.png) | Diagram of the enterprise evidence federation workflows, used in the extended proposal. |
| [controlled-evidence-chat.png](controlled-evidence-chat.png) | Illustration of chat as a controlled consumer of indexed evidence, used in the extended proposal. |

## How to read it

Start with [remote-server.md](remote-server.md) for the design options and the recommendation, then read [remote-server-extended.md](remote-server-extended.md) for the enterprise assessment and delivery program. The [roadmap index](../README.md) lists the other post-1.9 proposals.
