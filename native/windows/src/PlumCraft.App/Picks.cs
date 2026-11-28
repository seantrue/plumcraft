// Several picks on Windows (B180: "Shows a text box in Vary Choices, requires checkboxes"): a
// `multichoice` widget's choices, the core's (its own, or those of the input it is wired into), a
// CheckBox each, several ticked at once, with All and Clear and what is picked said above them. The
// face's editor shows it in a flyout from the row; the inspector in its row. Each tick sends the picks,
// comma-separated, in the order they were made (Vary Choices runs them in that order); a pick that is no
// longer a choice stays, marked. The core checks them (`row.set`). As the Mac's PicksView and the iPad's
// PicksController.

using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using PlumCraft.Models;

namespace PlumCraft.App;

static class Picks
{
    /// <summary>The words for no picks: Vary Choices takes every choice then.</summary>
    public const string Blank = "None picked: every choice";

    /// <summary>The check boxes for `w`; `changed` gets the picks after each tick, All or Clear.</summary>
    public static FrameworkElement Make(Widget w, Func<List<string>, Task> changed)
    {
        var picks = w.Picks;
        var boxes = new List<(string Pick, CheckBox Box)>();
        var summary = new TextBlock { Opacity = 0.7, FontSize = 12, VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
        var clear = new HyperlinkButton { Content = "Clear", Padding = new Thickness(4, 0, 4, 0) };
        var all = new HyperlinkButton { Content = "All", Padding = new Thickness(4, 0, 4, 0) };
        ToolTipService.SetToolTip(all, "Pick every choice");
        ToolTipService.SetToolTip(clear, "Pick none: every choice");
        var settingAll = false;
        void Refresh()
        {
            settingAll = true;
            foreach (var (pick, box) in boxes) box.IsChecked = picks.Contains(pick);
            settingAll = false;
            var n = boxes.Count(b => picks.Contains(b.Pick));
            summary.Text = picks.Count == 0 ? Blank : $"{n} of {boxes.Count} picked";
            clear.Visibility = picks.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        }
        async Task Set(List<string> p)
        {
            if (p.SequenceEqual(picks)) return;
            picks = p;
            Refresh();
            await changed(p);
        }
        var list = new StackPanel { Spacing = 0 };
        foreach (var c in w.Choices)
        {
            var pick = Widget.PickText(c.Value);
            var box = new CheckBox { Content = c.Label, IsEnabled = c.Disabled is null, MinWidth = 0 };
            if (c.Disabled is { } why) ToolTipService.SetToolTip(box, $"Not available here: {why}");
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(box, $"pick.{pick}");
            box.Checked += async (_, _) => { if (!settingAll) await Set(Widget.Toggled(picks, pick, true)); };
            box.Unchecked += async (_, _) => { if (!settingAll) await Set(Widget.Toggled(picks, pick, false)); };
            boxes.Add((pick, box));
            list.Children.Add(box);
        }
        // picks that are no longer choices stay, marked
        foreach (var gone in picks.Where(p => !boxes.Any(b => b.Pick == p)))
        {
            var t = new TextBlock { Text = $"{gone}?", Foreground = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.IndianRed) };
            ToolTipService.SetToolTip(t, "Picked, but not one of the choices now");
            list.Children.Add(t);
        }
        all.Click += async (_, _) =>
        {
            var p = picks.ToList();
            foreach (var (pick, box) in boxes) if (box.IsEnabled && !p.Contains(pick)) p.Add(pick);
            await Set(p);
        };
        clear.Click += async (_, _) => await Set(picks.Where(p => !boxes.Any(b => b.Pick == p)).ToList());
        var head = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
        head.Children.Add(summary);
        head.Children.Add(all);
        head.Children.Add(clear);
        var outer = new StackPanel { Spacing = 4, MinWidth = 200 };
        outer.Children.Add(head);
        outer.Children.Add(new ScrollViewer { Content = list, MaxHeight = 260, VerticalScrollBarVisibility = ScrollBarVisibility.Auto });
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(outer, "picks");
        Refresh();
        return outer;
    }
}
