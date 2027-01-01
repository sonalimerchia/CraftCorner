# Database

This will store data for the craft_corner app. The database will be hosted as Postgres on an e2-micro VM. I will manage migrations with atlas and handle backups to CloudStorage as necessary. 

Migrations and models live in the [backend folder](../backend/READme.md). This will just be for setup & backup information/notes

## Initial Model Diagram

![digram](./schema.svg)

### User

- id (uuid)
- name (string)

### Project

- id (uuid)
- name (string)
- user_id (uuid, FK to User)
- path (string)
- status (enum Abstract, Planning, Ready, In Progress, Done,  Shelved)
- type (enum Crochet, Knitting, Embroidery, Digital Art)
- deadline (optional, date)
- recipient (optional, string)

### Document

- id (uuid)
- name (string)
- project_id (FK to Project, optional for links only - means unassociated research link)
- path (string, optional - path in CloudStorage; Not set for shoppinglist)
- type (enum StitchCounter, Embroidery Planning File, Note, ShoppingList, Image, Link)
- created_at (ts)
- updated_at (ts)

Note: if I change the way the blob is interpreted for any of the document types, I will add a column for encoding_version,  push a change that explicitly sets encoding_version=2 for all new documents of that type/1 for all unedited blob types, set all null values in that column to 1, and make the column required. 

### ShoppingListItem

- id (uuid)
- name (string)
- user_id (uuid, FK to user)
- list_id (optional, FK to Document)
- store (optional string)
- note (multiline string)
- quantity (int, default 1)
- in_hand (boolean, default false)

Note: when hit a "checked out" button, delete all shopping list items that are "in hand"

### Thread Tracker

- dmc_id (int)
- user_id (uuid, FK to user)
- red (int <= 255)
- green (int <= 255)
- blue (int <= 255)
- lightness (int, 0 <= lightness <= 100)
- alpha (int, -128 <= alpha <= 127)
- beta (int, -128 <= beta <= 127)
- owned (boolean)

