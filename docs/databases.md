# Databases

Choose **New database** in the [local workspace](local-workspace.md) to start with Name, Status and Due date. The same records are available in Table, Board, Calendar, Gallery and List.

Choose a saved view from the tabs above the rows. On smaller windows, use the down arrow at the right of the tabs to see **All views**. A Notion view can use a different data source, layout, filter, sort or set of visible properties. New rows use the displayed source. If a view fails to load, Produktive keeps the previous view and reports the error.

![A database](images/database-dark.png)

- **Open a row** by clicking its title. Click an editable property to change it in place.
- **Search**: type in **Search** and press Return. Rows stay that hold every word you typed, in any column. Escape clears it.
- **Filter**: **Filter** lists the properties. Pick one, then its condition (is, contains, is before, is empty, is checked, … as fits the property) and its value: a choice for statuses and selects, typed for anything else. Rows narrow as you type. Each filter shows as a pill under the bar; click it to change it or delete it. Every filter must match.
- **Sort** lets you add properties in priority order. Click a sort pill to reverse it or × to remove it. Numeric properties sort by value, including negatives and decimals. Names use natural order, so Dag 2 comes before Dag 10.
- **Reset** takes every filter and sort off. They stay while the database is open and apply to every layout; Notion's saved views keep their own.
- **New row**: the **New** button, or Ctrl N (⌘N). It opens with its title ready to type.
- **Tick a checkbox** right in the table; the row stays closed.
- **Board**: databases with a status or select column switch between **Table** and **Board**. The board has a lane per choice, in Notion's order, and a card per row. Click a card to open it, or drag it to another lane to change its value. Each lane ends with **New**, which adds a row with that lane's value and opens it in the side peek.

![The board](images/board-light.png)

![Filters and sorts](images/filters-dark.png)

## Inline databases

An inline database shows up to 25 rows on its parent page. Click a row title to open it or click an editable property to change it there. Click the database title for its saved views, filters and property menus. A child database that has its own page stays a link.

![An inline database](images/inline-database-light.png)

## Change the properties

Click a column's name for its menu: type a new name and press Return to rename it, sort or filter by it, change its **Type** (text, number, select, multi-select, status, date, checkbox, URL, email, phone), or **Delete property** after a confirm. The **+** at the end of the header adds a property of the type you pick, named for its type and ready to rename. The table changes at once and reads the database again from Notion after the change lands. The title property can be renamed but keeps its type.

![A column's menu](images/column-menu-light.png)

## Change a row's properties

Open a row. Its properties are listed above its content, and most change in place:

| Property | How |
| --- | --- |
| Checkbox | Click it |
| Select, status | Click the value and pick a choice, or type to narrow the list and press Return (select also has **Clear**) |
| Multi-select | Click the value and tick the choices |
| A new select or multi-select choice | Type the exact name and choose **Create**. Return can choose a single matching option. Add new statuses in Notion |
| Text, URL, email, phone | Click the value, type and press Return. Escape keeps the old value |
| Number | Use a decimal point or comma. Leave the field empty to clear it. Invalid numbers keep the previous value |
| Date | Enter a valid day as `YYYY-MM-DD`. Changing the start day preserves an existing time, time zone and end date. A range cannot start after its end |

If Produktive asks you to reload an older saved date, refresh the page while online. Earlier versions only kept the start day in the offline copy. Reloading retrieves the time and end date before you edit it.

![Choosing a status](images/row-status-dark.png)

The table and board change with it. Formulas, rollups, relations, people, files and the created and edited times are Notion's to fill in, so they show but don't change here.

Status, select and multi-select values show as pills in Notion's colours, and checkboxes as ticks. Relations, files and rollups show as a count or a summary.

![A row opened as a page](images/row-light.png)

Produktive loads up to 500 rows at a time. When the count says **loaded**, choose **Load more** for the next group. Local search, filters, sorts and Markdown copy use the rows loaded so far.
