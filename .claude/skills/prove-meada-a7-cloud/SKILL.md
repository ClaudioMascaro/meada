---
name: prove-meada-a7-cloud
description: "Meada proof flows for AWS, GCP and Azure resources and SDK sides (A7). Read after /prove-meada."
disable-model-invocation: true
---

# Prove cloud resources and SDK sides (A7)

Read `.claude/skills/prove-meada/SKILL.md` first: it owns Scope, Sort, the answer-key rules, the verdicts and the receipt, and it sets `S`, `RUN` and `BASE`. Every A7 flow also follows the **Copies** and **Could fool you** paragraphs of [prove-meada-a7-config](../prove-meada-a7-config/SKILL.md).

## Answer keys

| Flow or surface | Flow kind | Answer key | Rung | Where it lives | Written by |
|---|---|---|---|---|---|
| A7 AWS type mapping, ARN extraction, SecureString, subscriptions, scope widening | new | #658/#642; independently authored neutral workspace | 4 | `aws.py`, [references/aws.md](../prove-meada/references/aws.md); HTTP also answers to stdio (1) | maintainer spec; independent checker |
| A7 Java 2.x, Go v2 and .NET AWS SDK forms, constructor evidence, exact hops, hidden names, environment provenance | new | #660/#642, independently generated source; coordinating brief supplies the operation inventory | 4 | `aws-sdk-jvm-go-dotnet.py`, [references/aws-sdk-jvm-go-dotnet.md](../prove-meada/references/aws-sdk-jvm-go-dotnet.md); HTTP additionally copies stdio (1) | maintainer spec and independent checker; explicit brief inventory |
| #775 Java builders held in a `private final` field, and the reflection guard | new, plus a tightened existing guard | #775; the probe's README and a Java run of each case on a stub SDK (`oracle/java-run.txt`); the base binary for the case the change does not touch | 4 + 1 | `aws-java-private-fields.py`, `$S/aws-java-private-fields/` | the PR's author, from #775 and the Java run |
| A7 Azure SDK forms in JS/TS, Python, Java, Go and C#, exact named receivers, canonical selectors and scoped subscription companions | new | #670/#642 and official SDK inventory; generated neutral sources and source-derived whole side sets | 4 | `azure-sdk.py`, [references/azure-sdk.md](../prove-meada/references/azure-sdk.md); HTTP additionally copies stdio (1) | maintainer spec, official SDK research and fresh checker |
| A7 GCP SDK forms in JS/TS, Python, Java, Go and C#, constructor and named-handle evidence, subscription subtype and scoped environments | new | #668/#642, official SDK samples and coordinating inventory; generated source predates product answers | 4 | `gcp-sdk.py`, [references/gcp-sdk.md](../prove-meada/references/gcp-sdk.md); HTTP additionally copies stdio (1), existing flows answer to exact base | maintainer spec, official SDK research and independent checker |
| A7 JavaScript v3/TypeScript and boto3 SDK sides, origins and hidden names | new, plus existing SQS controls | #659/#642; exact base on identical SQS input; HTTP/console copy stdio/CLI | 4 + 1 | `aws-sdk.py`, [references/aws-sdk.md](../prove-meada/references/aws-sdk.md), neutral pre-answer oracle and complete exported side/link sets | maintainer spec; independent checker; base binary |

## Flows

| Flow | Stories | Surfaces | Entries (`$S/infra.tsv`, `$S/corpus.tsv`) | Check | State |
|---|---|---|---|---|---|
| AWS SNS/EventBridge/Kinesis, DynamoDB/RDS/ElastiCache/SSM/Secrets Manager provisioners, ARN extraction, SecureString and SNS/EventBridge subscriptions | #658, #642 32 to 43 and 57 to 60 | CLI export/status, MCP stdio and HTTP | independently generated neutral AWS workspace | `aws.py --head-bin BIN --base-bin BASE --run DIR` and `aws.py --json-values --head-bin BIN --run DIR` ([aws.md](../prove-meada/references/aws.md)) | landed (#658) |
| AWS JavaScript v3/TypeScript and boto3 SDK use sides, literal/environment names, constructor origin, hidden bindings and name-matched-hop refusal | #659 and #642 | CLI export/status, MCP stdio and HTTP, console query/export API and loaded graph | independently generated neutral SDK workspace and existing SQS control | `aws-sdk.py --head-bin BIN --base-bin BASE --ui-bin UI_BIN --ui-dir ui/dist --run DIR` ([aws-sdk.md](../prove-meada/references/aws-sdk.md)) | #659 |
| Java 2.x, Go v2 and .NET AWS SDK sides, constructor/exact-hop evidence, hidden names and environment provenance | #660; #642 use sides | CLI export/status, MCP stdio and HTTP; console viewer for version bump | independent neutral SDK and provisioner repositories | `aws-sdk-jvm-go-dotnet.py --head-bin BIN --run DIR --http` ([aws-sdk-jvm-go-dotnet.md](../prove-meada/references/aws-sdk-jvm-go-dotnet.md)), all-corpus base parity and console viewer | landed with #660, must run on the built change |
| Java builders held in a `private final` field beside another file's variable of its name; a repository or a file that reads fields by reflection | #775 | CLI export | the probe `aws-java-private-fields/`, three repositories | `aws-java-private-fields.py --head-bin BIN --base-bin BASE --run DIR` | #775 |
| Infrastructure contracts: SDK and config use sides, subscriptions | 32 to 43, 57, 58 | CLI export and status, MCP | `terraform-sqs`, `sam-rust`, `crossplane-aws` | to write | pending |
| GCP provisioners, qualified Pub/Sub subscriptions, exact identifiers, typed keys and Cloud Run container image/environment scope | #667; #642 32 to 49, 57 to 64 | CLI export/status, MCP stdio/HTTP | neutral generated GCP workspace | `gcp.py --head-bin BIN --run DIR` ([gcp.md](../prove-meada/references/gcp.md)) | #667 |
| GCP SDK topic publish, subscription receive, bucket write/read and secret access in JS/TS, Python, Java, Go and C#; constructor certainty, exact named factories and scoped environments | #668/#642 and official SDK inventory | CLI export, MCP stdio/HTTP | neutral sources and oracle written before product answers; base controls for shared paths | `gcp-sdk.py --head-bin BIN --run DIR --http` and mandatory supplemental probes ([gcp-sdk.md](../prove-meada/references/gcp-sdk.md)) | #668 |
| Azure Service Bus/Event Hubs, Storage account/container and Key Vault provisioners, exact identifiers/inferred keys, Function images/archives/app settings | #669/#642 | CLI export/status, MCP stdio and HTTP | independently generated neutral Azure/function workspace | `azure.py --head-bin BIN --run DIR --http` ([azure.md](../prove-meada/references/azure.md)) | #669 |
| Azure SDK Service Bus/Event Hubs, Blob and Key Vault sides in JS/TS, Python, Java, Go and C#; exact origins, receiver identities and scoped companions | #670/#642 and official operation inventory | CLI export/status, MCP stdio/HTTP, read-only stored queries | neutral generated source, pre-answer whole-role oracle and frozen baseline controls | `azure-sdk.py --head-bin BIN --run DIR --http` plus mandatory supplementary probes ([azure-sdk.md](../prove-meada/references/azure-sdk.md)) | #670 |

For #667 GCP resources and Cloud Run, run `python3 $S/gcp.py --head-bin "$RUN/bin/meada-head" --run "$RUN/gcp"` and inspect complete identities, subscription filters, workload scopes and transport answers ([references/gcp.md](../prove-meada/references/gcp.md)).

For #670 Azure SDK sides, run `python3 $S/azure-sdk.py --head-bin "$RUN/bin/meada-head" --run "$RUN/azure-sdk" --http`. Judge the entire five-group inventory, both JS/TS sources, exact factory frames, refusal controls, canonical identities, filtered delivery, scoped companions and refresh against #670/#642. [references/azure-sdk.md](../prove-meada/references/azure-sdk.md) fixes mandatory supplementary probes and private-identity/credential limits; the script is same-agent scaffolding, never independent acceptance. Preserve #669 Azure, GCP/AWS, native C# and workload environment flows with their existing answer keys.

For #668 GCP SDK sides, run `python3 $S/gcp-sdk.py --head-bin "$RUN/bin/meada-head" --run "$RUN/gcp-sdk" --http`. Judge complete sides, provision links, subscription delivery, refusal controls, environment provenance and refresh against #668/#642 and the official inventory. [references/gcp-sdk.md](../prove-meada/references/gcp-sdk.md) names mandatory additional exact-frame, same-file scope, typed-helper and workload probes; the script alone is a minimum. Preserve existing AWS/native brokers and #667/#663 through their flows and exact-base controls.

For #660's Java, Go and C# AWS SDK use sides, run `python3 $S/aws-sdk-jvm-go-dotnet.py --head-bin "$RUN/bin/meada-head" --run "$RUN/aws-sdk" --http`; inspect whole side/provision sets, controls, environment provenance and every raw transport answer. [references/aws-sdk-jvm-go-dotnet.md](../prove-meada/references/aws-sdk-jvm-go-dotnet.md) fixes the neutral input inventory and limits; all-corpus base parity and console viewer checks also apply to the Cargo version bump.

For #775's field builders, run `python3 $S/aws-java-private-fields.py --head-bin "$RUN/bin/meada-head" --base-bin "$RUN/bin/meada-base" --run "$RUN/aws-java-private-fields"`. Each case is its own repository, and `checks.json` compares each DynamoDB side of both binaries with the key in `README.md`: case a, the change (base unnamed, head names `kept-private` and `own-private`); case b, its guard (a reflective read elsewhere in the repository keeps `keptField` unnamed on both, `ownField` named on both as a control); case c, the tighter guard (a reflective method reference in the file: the base names `held-old`, the head none). Read `java-run.txt` against the key: a name is right only where every run of the case sends it.

The `dynamodb-transactions` flow covers #894 with the Java and Go sources and
21 expected sides in [the neutral answer key](../prove-meada/scripts/dynamodb-transactions/README.md).
The older SDK fixture is unchanged. The new flow runs on the head; the base
comparison remains a maintainer decision.
