//! Exercises the crate's public API the way a control-plane caller would.

use nirman_policy::{
    ApprovalChoice, ApprovalContext, ApprovalExpiryClock, ApprovalGatePolicyEngine, ApprovalGrant,
    ApprovalIdentity, AutonomousActionClass, AutonomousBuildPolicy, GoalLevelTerminalCondition,
    GoalObservation, GoalTermination, NetworkCategory, OperationKind, PolicyEngine, PolicyOutcome,
    PolicyRequest, RemainingRequirement, RequirementDecision, RiskClass, RiskClassifier,
    SandboxProfile, StopProposal, TerminationCoordinator, UsageDeadline, classify_risk,
    is_protected_path,
};
use std::path::Path;
use std::time::Duration;

fn engine() -> PolicyEngine {
    PolicyEngine::new(r"C:\Nirman\sid\p")
        .with_granted_external_path(r"D:\approved")
        .with_approved_package_source("repo.maven.apache.org")
}

#[test]
fn a_workspace_read_is_allowed() {
    let decision = engine().evaluate(&PolicyRequest::read_file(r"C:\Nirman\sid\p\app\Main.kt"));
    assert_eq!(decision.outcome, PolicyOutcome::Allow);
    assert!(decision.is_allowed());
    assert!(!decision.is_denied());
    assert_eq!(decision.risk_class, RiskClass::ROUTINE);
    assert_eq!(decision.matched_rule, "path.workspace_read");
}

#[test]
fn a_secret_read_is_denied() {
    assert!(is_protected_path(Path::new(r"C:\Users\pavan\.ssh\id_rsa")));
    let decision = engine().evaluate(&PolicyRequest::read_file(r"C:\Users\pavan\.ssh\id_rsa"));
    assert_eq!(decision.outcome, PolicyOutcome::Deny);
    assert!(decision.is_denied());
    assert_eq!(decision.matched_rule, "path.protected");
}

#[test]
fn a_granted_external_read_is_allowed() {
    let decision = engine().evaluate(&PolicyRequest::read_file(r"D:\approved\input.txt"));
    assert_eq!(decision.outcome, PolicyOutcome::Allow);
    assert_eq!(decision.matched_rule, "path.granted_external");
}

#[test]
fn approved_package_traffic_is_allowed() {
    let request = PolicyRequest::network(NetworkCategory::PackageManagerTraffic)
        .with_network_destination("repo.maven.apache.org");
    assert_eq!(engine().evaluate(&request).outcome, PolicyOutcome::Allow);
}

#[test]
fn unapproved_network_categories_are_denied() {
    for category in [
        NetworkCategory::AndroidRuntimeTraffic,
        NetworkCategory::EmulatorTraffic,
        NetworkCategory::ExternalToolTraffic,
    ] {
        let decision = engine().evaluate(&PolicyRequest::network(category));
        assert_eq!(decision.outcome, PolicyOutcome::Deny, "{category:?}");
    }
}

#[test]
fn high_risk_profile_denies_network_access() {
    let request = PolicyRequest::network(NetworkCategory::ProviderTraffic)
        .with_sandbox_profile(SandboxProfile::HighRiskRestrictedProcess);
    let decision = engine().evaluate(&request);
    assert_eq!(decision.outcome, PolicyOutcome::Deny);
    assert_eq!(decision.matched_rule, "sandbox.network_denied");
}

#[test]
fn a_worker_cannot_weaken_its_sandbox_profile() {
    let current = SandboxProfile::AUTONOMOUS_DEFAULT;
    assert_eq!(current, SandboxProfile::RestrictedProcess);
    assert!(current.weaken(SandboxProfile::TrustedLocal).is_err());
    assert_eq!(
        current.weaken(SandboxProfile::ReviewOnly),
        Ok(SandboxProfile::ReviewOnly)
    );
    assert!(SandboxProfile::ReviewOnly.is_at_least_as_restrictive(current));
}

#[test]
fn command_traversal_and_chaining_are_denied() {
    let traversal = engine().evaluate(&PolicyRequest::execute(r"type ..\secret"));
    assert_eq!(traversal.outcome, PolicyOutcome::Deny);
    assert_eq!(traversal.matched_rule, "command.path_traversal");

    let chaining = engine().evaluate(&PolicyRequest::execute("cargo test | sh"));
    assert_eq!(chaining.outcome, PolicyOutcome::Deny);
    assert_eq!(chaining.matched_rule, "command.shell_chaining");
}

#[test]
fn risk_classification_is_public_and_deterministic() {
    assert_eq!(
        classify_risk(&PolicyRequest::read_file("a")),
        RiskClass::ROUTINE
    );
    assert_eq!(
        classify_risk(&PolicyRequest::execute("rm -rf .")),
        RiskClass::HARD_GATED
    );
    assert_eq!(
        PolicyRequest::execute("cargo test").operation,
        OperationKind::ExecuteCommand
    );
    assert_eq!(
        RiskClassifier::new().classify(&PolicyRequest::execute("rm -rf .")),
        RiskClass::HARD_GATED
    );
}

#[test]
fn the_autonomous_policy_hard_gates_external_effects() {
    let policy = AutonomousBuildPolicy::new();
    assert_eq!(policy.name(), "Autonomous-build");
    assert!(policy.admits_without_approval(AutonomousActionClass::Build));
    assert!(policy.admits_without_approval(AutonomousActionClass::DependencyInstallation));
    for class in [
        AutonomousActionClass::Deployment,
        AutonomousActionClass::ReleaseSigning,
        AutonomousActionClass::RemotePush,
        AutonomousActionClass::Publishing,
        AutonomousActionClass::RawCredentialUse,
        AutonomousActionClass::DestructiveCommand,
    ] {
        assert!(!policy.admits_without_approval(class), "{class:?}");
        assert!(policy.boundary(class).is_hard_gated(), "{class:?}");
    }
}

#[test]
fn an_approval_is_bound_to_its_context() {
    let gate = ApprovalGatePolicyEngine::new(engine());
    let identity = ApprovalIdentity::new("task-1", "req-1", r"C:\Nirman\sid\p", 3, 2);
    let request =
        PolicyRequest::write_file(r"C:\Nirman\sid\p\a.txt").with_risk_class(RiskClass::PRIVILEGED);
    let gated = gate.gate(&identity, &request);
    assert_eq!(gated.outcome(), PolicyOutcome::Ask);
    let approval = gated.approval().expect("an ask has an approval");
    let grant =
        ApprovalGrant::from_choice(approval, ApprovalChoice::ApproveOnce, None).expect("a grant");
    assert!(gated.grants(&grant, None));

    let moved = ApprovalContext {
        policy_revision: 3,
        ..approval.context()
    };
    assert!(!approval.is_pending(&moved, Duration::ZERO, ApprovalExpiryClock::default()));
}

#[test]
fn usage_deadlines_cannot_end_a_goal() {
    let coordinator = TerminationCoordinator::new();
    for deadline in UsageDeadline::ALL {
        assert!(
            !coordinator
                .admit(StopProposal::usage(deadline))
                .is_admitted()
        );
    }
    let exhausted = GoalObservation {
        remaining_requirements: vec![RemainingRequirement::decided(RequirementDecision::Blocked)],
        ..GoalObservation::new()
    };
    assert_eq!(
        coordinator
            .evaluate(&exhausted)
            .termination()
            .map(GoalTermination::condition),
        Some(GoalLevelTerminalCondition::NoIndependentWorkRemains)
    );

    let continuing = GoalObservation {
        remaining_requirements: vec![
            RemainingRequirement::decided(RequirementDecision::UserRequired),
            RemainingRequirement::active(),
        ],
        ..GoalObservation::new()
    };
    assert!(coordinator.evaluate(&continuing).should_continue());
}
