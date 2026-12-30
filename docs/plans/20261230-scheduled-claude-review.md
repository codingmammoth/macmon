# Scheduled Claude review window

## Behavior and decisions

Apply Jelle's requested policy from
[Semonto backend PR #6393](https://github.com/codingmammoth/semontobackend/pull/6393)
to Coding Mammoth's macmon fork. Give the scheduled reviewer two hours per
reviewable head, verify the scheduled-review marker and current-head findings,
and report a missing review to
Jelle. Keep the existing maintainer review and validation. No product, JSON,
Prometheus, library API, config, dependency or scheduler change is included.

## Checklist

- [x] Document the bounded Claude window and current-head finding checks.
- [x] Walk through an on-time review, changed head, applicable earlier findings,
  and a missing or late review.
- [x] Run the existing required checks and record their result.
- [ ] Publish the issue-linked PR, then complete and retain this plan.
