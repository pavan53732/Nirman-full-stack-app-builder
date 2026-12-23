using System.Globalization;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Nirman.App.Presentation;

namespace Nirman.App.Views;

/// <summary>One choice the user made on an Action Center card.</summary>
/// <param name="CardId">The card the choice belongs to.</param>
/// <param name="Choice">One of the canonical five: APPROVE_ONCE, APPROVE_FOR_SESSION, DENY_ONCE, DENY_TASK, or PAUSE_UNTIL_LATER.</param>
public sealed class DecisionChoiceRequestedEventArgs(string cardId, string choice) : EventArgs
{
    /// <summary>The card identity.</summary>
    public string CardId { get; } = cardId;

    /// <summary>The choice token.</summary>
    public string Choice { get; } = choice;
}

/// <summary>
/// Renders one pending decision with its five fields and the choices policy
/// offers. The card sends a choice; it never answers one. When the supervisor
/// does not serve <c>decision.resolve</c> the choices are disabled and the
/// reason is stated in words.
/// </summary>
public sealed partial class WorkspaceActionCenterCard : UserControl
{
    /// <summary>The approve-once choice.</summary>
    public const string ApproveOnce = "APPROVE_ONCE";

    /// <summary>The approve-for-session choice, bounded by a session identity.</summary>
    public const string ApproveSession = "APPROVE_FOR_SESSION";

    /// <summary>The deny-once choice.</summary>
    public const string DenyOnce = "DENY_ONCE";

    /// <summary>The deny-task choice.</summary>
    public const string DenyTask = "DENY_TASK";

    /// <summary>The pause-until-later choice.</summary>
    public const string Pause = "PAUSE_UNTIL_LATER";

    private readonly DispatcherTimer _countdown = new() { Interval = TimeSpan.FromSeconds(1) };
    private DateTimeOffset? _expiresAt;
    private bool _resolveServable;
    private bool _expired;

    /// <summary>Creates an empty card.</summary>
    public WorkspaceActionCenterCard()
    {
        InitializeComponent();
        _countdown.Tick += OnCountdownTick;
    }

    /// <summary>Raised when the user picks a choice.</summary>
    public event EventHandler<DecisionChoiceRequestedEventArgs>? ChoiceRequested;

    /// <summary>The card being shown.</summary>
    public ActionCenterCard? Card { get; private set; }

    /// <summary>
    /// Fills the card.
    /// </summary>
    /// <param name="card">The projected card.</param>
    /// <param name="expiresAt">When the decision stops being current, when the supervisor reported it.</param>
    /// <param name="resolveServable">Whether this build serves <c>decision.resolve</c>.</param>
    /// <param name="unavailableReason">The supervisor's reason the command is unavailable, when it is.</param>
    public void SetCard(
        ActionCenterCard card,
        DateTimeOffset? expiresAt,
        bool resolveServable,
        string? unavailableReason)
    {
        ArgumentNullException.ThrowIfNull(card);
        Card = card;
        _expiresAt = expiresAt;
        _resolveServable = resolveServable;
        _expired = false;

        SubjectText.Text = card.Operation;
        AuthorityText.Text = card.OwningAuthority;
        ActionText.Text = DescribeAction(card);
        ConsequenceText.Text = card.Consequence;
        PolicyReasonText.Text = "Why: " + card.PolicyReason;
        AccessibleSummaryText.Text = card.AccessibleSummary;
        AutomationProperties.SetName(this, "Decision: " + card.Operation);
        AutomationProperties.SetHelpText(this, card.AccessibleSummary);

        BuildChoices(card);
        AvailabilityText.Text = resolveServable
            ? string.Empty
            : "Decisions cannot be answered yet. " + (unavailableReason ?? "This build does not serve the command.");
        AvailabilityText.Visibility = resolveServable ? Visibility.Collapsed : Visibility.Visible;

        UpdateExpiry();
        if (expiresAt is not null)
        {
            _countdown.Start();
        }
        else
        {
            _countdown.Stop();
        }
    }

    /// <summary>Stops the expiry countdown; called when the card leaves the tree.</summary>
    public void StopCountdown() => _countdown.Stop();

    private static string DescribeAction(ActionCenterCard card)
    {
        var offered = new List<string>();
        if (card.CanAllow)
        {
            offered.Add("allow");
        }

        if (card.CanAsk)
        {
            offered.Add("ask");
        }

        if (card.CanDeny)
        {
            offered.Add("deny");
        }

        return offered.Count == 0
            ? "Policy offered no choice; the decision cannot be answered from this card."
            : "Policy offers " + string.Join(", ", offered) + ".";
    }

    private void BuildChoices(ActionCenterCard card)
    {
        ChoiceStack.Children.Clear();
        AddChoice("Approve once", ApproveOnce, card.CanAllow, "NirmanSubtleButtonStyle", "Allows this one operation.");
        AddChoice("Deny once", DenyOnce, card.CanDeny, "NirmanDangerButtonStyle", "Refuses this one operation.");
        AddChoice("Pause", Pause, card.CanAsk, "NirmanGhostButtonStyle", "Defers the decision; the task keeps its place.");

        if (card.CanAllow || card.CanDeny)
        {
            var more = new Button
            {
                Content = "More choices",
                HorizontalAlignment = HorizontalAlignment.Stretch,
                Style = ResolveStyle("NirmanGhostButtonStyle"),
            };
            AutomationProperties.SetName(more, "More choices for this decision");
            var flyout = new MenuFlyout();
            if (card.CanAllow)
            {
                var sessionChoice = ChoiceItem(
                    "Approve for session",
                    ApproveSession,
                    "Allows this operation for the rest of the session. It needs a session identity, which this build does not hold, so it stays unavailable.");
                sessionChoice.IsEnabled = false;
                flyout.Items.Add(sessionChoice);
            }

            if (card.CanDeny)
            {
                flyout.Items.Add(ChoiceItem("Deny task", DenyTask, "Refuses the operation and stops the task through the lifecycle authority."));
            }

            more.Flyout = flyout;
            ChoiceStack.Children.Add(more);
        }
    }

    private MenuFlyoutItem ChoiceItem(string text, string choice, string help)
    {
        var item = new MenuFlyoutItem { Text = text, Tag = choice };
        AutomationProperties.SetName(item, text);
        AutomationProperties.SetHelpText(item, help);
        item.Click += (_, _) => RaiseChoice(choice);
        return item;
    }

    private void AddChoice(string text, string choice, bool offered, string styleKey, string help)
    {
        var button = new Button
        {
            Content = text,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            Style = ResolveStyle(styleKey),
        };
        AutomationProperties.SetName(button, text);
        AutomationProperties.SetHelpText(button, help);
        button.Click += (_, _) => RaiseChoice(choice);
        button.IsEnabled = offered && _resolveServable && !_expired;
        if (!offered)
        {
            AutomationProperties.SetHelpText(button, help + " Policy did not offer this choice.");
        }

        ChoiceStack.Children.Add(button);
    }

    private static Style? ResolveStyle(string key) =>
        Application.Current is { } application
        && application.Resources.TryGetValue(key, out var style)
        && style is Style resolved
            ? resolved
            : null;

    private void RaiseChoice(string choice)
    {
        if (Card is null || !_resolveServable || _expired)
        {
            return;
        }

        ChoiceRequested?.Invoke(this, new DecisionChoiceRequestedEventArgs(Card.CardId, choice));
    }

    private void OnCountdownTick(object? sender, object args) => UpdateExpiry();

    private void UpdateExpiry()
    {
        if (_expiresAt is not { } expires)
        {
            ExpiryText.Text = "No expiry reported.";
            return;
        }

        var remaining = expires - DateTimeOffset.UtcNow;
        if (remaining <= TimeSpan.Zero)
        {
            _expired = true;
            _countdown.Stop();
            ExpiryText.Text = "Expired. This decision is no longer current; refresh the project to see the supervisor's state.";
            foreach (var child in ChoiceStack.Children)
            {
                if (child is Button button)
                {
                    button.IsEnabled = false;
                }
            }

            return;
        }

        _expired = false;
        ExpiryText.Text = "Expires in " + FormatRemaining(remaining) + ".";
    }

    private static string FormatRemaining(TimeSpan remaining) =>
        remaining.TotalMinutes >= 1
            ? FormattableString.Invariant($"{(int)remaining.TotalMinutes}m {remaining.Seconds:00}s")
            : FormattableString.Invariant($"{remaining.Seconds}s");
}
