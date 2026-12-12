# Container images and executed code

Links image builders to the workloads running their images and the local code included in the build.

## Interface

The reader summarizes build configuration, including Jib destinations and Dockerfile inputs. Preparation resolves image-name patterns and environment projection preserves the container running the code. `[config.rs:read]` `[jib.rs:gradle]` `[dockerfile.rs:executions]` `[patterns.rs:prepare]` `[environment.rs:scoped_values]`

With `[[helm_env]]`, the reader extracts scalar entries at the declared key in charts containing `Chart.yaml`. Each `values-<env>.yaml` or `.yml` overrides the base values. With no variants, the base forms one environment. `[config.rs:chart_envs]` `[config.rs:laid]`

## Invariants

A linker assigns no level, and a side has no cap: the level of each side and each link comes from its marks, computed in `meada_core::marks`. `[../../meada-core/src/marks.rs:level](../../meada-core/src/marks.rs)`

When a Compose service names a concrete image and its Dockerfile reads no files from the
build context, Meada keeps the link to the image builder. That link alone cannot make the
service run the entire repository. A missing `COPY` source keeps the context at `inferred`. `[dockerfile.rs:executions]` `[rows.rs:image_rows]`

When Dockerfile inputs cannot be determined, the reader can attribute the entire context as inferred evidence. Verified code paths stay inside the repository. `[dockerfile.rs:executions]` `[code.rs:checked]`

Only the package that owns the chart receives that environment for channel resolution. When every environment of every chart that sets the variable agrees on a literal, the evidence can reach `declared`. A missing value in one of those environments or differing values cap results at `inferred`. `[environment.rs:entries]` `[environment.rs:values]` `[environment.rs:resolve]`

Each image provider and each runner records the mark of its pair. A side named through a workload's environment gets one `workload-env` mark in place of its marks for its value. Its variant follows the level the sources give the side, and when several sources give the same name, that level is the strongest source's. `[environment.rs:environment_marks]` `[environment.rs:resolve]`

## Side Effects

Indexing checks paths in the checkout and reads the Dockerfile. Preparing image candidates updates exports in memory. `[code.rs:checked]` `[dockerfile.rs:executions]` `[patterns.rs:prepare]`

The reader lists chart files and reads the base from the checkout. Exceeding the file budget skips the builder being read or drops the entire Helm environment. `[config.rs:chart_envs]` `[config.rs:builder]` `[config.rs:IMAGE_STORED_MAX]`

## Verification

From the repository root, run `cargo test -p meada --test it -- images:: helm_env::`.
