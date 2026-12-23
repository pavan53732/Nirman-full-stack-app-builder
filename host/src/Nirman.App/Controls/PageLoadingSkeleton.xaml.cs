using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Nirman.App.Controls;

/// <summary>
/// The loading state of one page. It is shown while a page is still assembling
/// the record it displays, occupies the same region the record will occupy, and
/// collapses as soon as the record arrives, so the first paint is a skeleton
/// instead of a bare empty line and the content does not shift when it lands.
/// It shows no progress figure and no elapsed time: a skeleton is a shape, not
/// a measure of work (ADR-218).
/// </summary>
public sealed partial class PageLoadingSkeleton : UserControl
{
    /// <summary>Whether the skeleton is shown.</summary>
    public static readonly DependencyProperty IsActiveProperty = DependencyProperty.Register(
        nameof(IsActive),
        typeof(bool),
        typeof(PageLoadingSkeleton),
        new PropertyMetadata(false, OnIsActiveChanged));

    /// <summary>Creates the skeleton, hidden.</summary>
    public PageLoadingSkeleton()
    {
        InitializeComponent();
        Visibility = Visibility.Collapsed;
    }

    /// <summary>Whether the skeleton is shown.</summary>
    public bool IsActive
    {
        get => (bool)GetValue(IsActiveProperty);
        set => SetValue(IsActiveProperty, value);
    }

    private static void OnIsActiveChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args)
    {
        var skeleton = (PageLoadingSkeleton)sender;
        skeleton.Visibility = skeleton.IsActive ? Visibility.Visible : Visibility.Collapsed;
        AutomationProperties.SetName(
            skeleton,
            skeleton.IsActive ? "Loading" : "Loaded");
    }
}
