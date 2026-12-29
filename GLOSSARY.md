# Monip

Monip is a single-user double-entry ledger. Every movement is a
**Transaction** with two balanced **Legs** on **Accounts**; all amounts are
integer cents in the ledger's single currency (BRL).

## Language

### Ledger core

**Account**:
A named place money can be on, of one kind — **Wallet**, **Savings
account**, **External account**, or **Equity account** — which decides
whether it counts toward **Net worth**. Account names are unique across
the ledger, case-sensitively.
_Avoid_: wallet, when any kind is meant

**Wallet**:
A top-level owned **Account**: money the user holds in their own
accounts. A wallet is the parent a **Savings account** lives inside, and
both count toward **Net worth**.

**Savings account**:
An owned **Account** living inside exactly one **Wallet**, its parent, for
money reserved out of that wallet's main balance. It carries its own
**Legs** and balance, so moving money between a wallet and its savings
account leaves **Net worth** unchanged while both balances move.
_Avoid_: bucket

**External account**:
A non-owned **Account** standing for the outside counterpart of a
**Transaction** — who money came from or went to outside the ledger. It
never counts toward **Net worth**.

**Equity account**:
A non-owned **Account** that is the counterpart for money whose
origin is not another recorded movement, such as the balance existing
before the first **Transaction**. It never counts toward **Net worth**.
_Avoid_: opening balance, for the account itself; the **Opening
balance** posting goes to an equity account named "Opening balance"

**Transaction**:
A dated, described movement with exactly two **Legs**, on different
**Accounts**, whose signed amounts are non-zero and sum to zero. One
optional **Category** may be attached. It is the one canonical record,
whether entered manually, imported by a **Sync**, or posted as an
**Opening balance**.
_Avoid_: transfer, operation, as names for the record itself

**Leg**:
One side of a **Transaction**: a signed amount on one **Account**, the
opposite of the other leg's amount.

**Transfer**:
A manually entered **Transaction** shaped as a positive amount leaving
one account and arriving at another. Both manual entry screens — the
transaction form and the operation screen — create this same record.

**Category**:
A flat label optionally attached to a **Transaction**, for classifying
and reporting it. A category is not an **Account**: it carries no legs
and no balance of its own.
_Avoid_: tag, to suggest several can be attached; a transaction carries
at most one

**Payment method**:
A **Wallet**'s way of paying or receiving money, referenced by a **Leg**:
it has one **Payment method kind** and a stored identifier — a masked Pix
key, a card's last 4 digits, or none for cash. A **Savings account** leg
can reference a method of its parent **Wallet**, inherited rather than
owned. A payment method is not an **Account**: it carries no legs and no
balance of its own.
_Avoid_: instrument

**Payment method kind**:
One of the closed kinds a **Payment method** can be — `pix`,
`credit_card`, `debit_card`, or `cash` — deciding how its identifier is
validated and stored, whether several may exist on one wallet, and
whether it may be virtual (cards only).
_Avoid_: payment type

**Account balance**:
The sum of the amounts of all **Legs** on an **Account**, over all time.

**Net worth**:
The sum of the **Account balances** of owned accounts — wallets and the
savings accounts inside them. External and equity accounts are excluded,
so moves between owned accounts do not change it.

**Category total**:
For a period, the sum of the owned-account **Legs** of transactions
carrying one **Category**: money out to an external account is negative,
money in is positive, and moves between owned accounts cancel to zero.

### Pluggy sync

**Sync**:
One run importing the posted transactions of a single Pluggy BANK
account in BRL into one chosen **Wallet** over a date window. Each
imported row becomes a **Transaction** with a signed wallet leg and the
opposite leg on its **Import target**. A sync assigns no **Category** and
never posts an **Opening balance**.

**Counterparty**:
The name a Pluggy row resolves to for its opposite leg: the structured
payer, receiver, or merchant when present, otherwise a name recovered by
a **Description rule** — for a savings move, the savings account named.

**Import target**:
The **Account** a synced row's opposite leg lands on: an **External
account** for a **Counterparty**, or a **Savings account** inside the
synced wallet for money reserved into or withdrawn from it.
Targets are reused when they already exist and created during the sync
when they do not.

**Description rule**:
One ordered prefix rule in a connector's pack, turning a Pluggy
description into an **Import target**: reserved/withdrawn prefixes name
a savings account, sent/received and payment prefixes name an external
counterparty. Savings rules match first, then the structured
**Counterparty**, then the remaining description rules; a savings prefix
whose amount sign contradicts it is skipped, never guessed.

**Skipped transaction**:
A Pluggy row a **Sync** did not import, reported only in that sync's
response — never stored — with one reason: pending, unknown status,
unsupported amount, invalid date, no counterparty, name collision, or
sign mismatch. The per-reason counters are totals of these records.

**Name collision**:
A savings **Import target** name already used by an account that is not
a savings account of the synced wallet; the row is a **Skipped
transaction** and the blocking account is reported by name, id, and
kind. An external name taken by a non-external account does not collide:
the row imports under a suffixed external account, reused later.

**Duplicate**:
A Pluggy row whose import identity — the institution's provider id when
present, otherwise the Pluggy transaction id — was already imported.
It is counted, not re-created, and is not a **Skipped transaction**.

**Pluggy balance**:
The balance the provider reports for a Pluggy account, read when a
**Sync** starts. It is an external reported figure, not a sum of Monip
**Legs**, and may be absent.

**Implied opening balance**:
The **Pluggy balance** minus the synced wallet's **Account balance**
after the import, when a Pluggy balance was reported: the pre-import
balance the imported history implies. It counts only the wallet's own
legs — savings accounts inside it are excluded and keep their own
separate openings. A sync only reports it; posting it is a separate,
user-confirmed step.

**Opening balance**:
The single **Transaction** posting a confirmed **Implied opening
balance**: the amount on the wallet, the opposite on the equity account
named "Opening balance", dated the day before the wallet's earliest
transaction. Posting is idempotent per Pluggy account and wallet —
replaying the same amount creates nothing, and a different amount is
refused until the existing posting is deleted.
