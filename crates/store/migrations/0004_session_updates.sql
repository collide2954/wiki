-- D389, D70: the Loro updates of each live session, written each second.
-- The updates of a page, in order, rebuild its session. They are also the
-- record of each keystroke for the replay of D41. Rows are only added;
-- the compaction of D139 comes later.
create table session_updates (
    wiki bigint not null default 1,
    title text not null,
    seq bigint generated always as identity,
    saved_at timestamptz not null default now(),
    body bytea not null,
    primary key (wiki, title, seq)
);
