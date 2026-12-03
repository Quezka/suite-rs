CREATE TABLE Persona (
    cf CHAR(16) NOT NULL,
    nome VARCHAR(50) NOT NULL,
    cognome VARCHAR(50) NOT NULL,
    email VARCHAR(50),
    PRIMARY KEY (cf)
) ENGINE=InnoDB;

CREATE TABLE Studente (
    cf CHAR(16) NOT NULL,
    matricola CHAR(8) NOT NULL,
    anno_corso INT NOT NULL,
    PRIMARY KEY (cf),
    FOREIGN KEY (cf) REFERENCES Persona (cf)
) ENGINE=InnoDB;

CREATE TABLE Docente (
    cf CHAR(16) NOT NULL,
    ruolo VARCHAR(50) NOT NULL,
    PRIMARY KEY (cf),
    FOREIGN KEY (cf) REFERENCES Persona (cf)
) ENGINE=InnoDB;

CREATE TABLE Corso (
    codice CHAR(6) NOT NULL,
    titolo VARCHAR(50) NOT NULL,
    cfu INT NOT NULL,
    cf_docente CHAR(16) NOT NULL,
    PRIMARY KEY (codice),
    FOREIGN KEY (cf_docente) REFERENCES Docente (cf)
) ENGINE=InnoDB;

CREATE TABLE Esame (
    cf_studente CHAR(16) NOT NULL,
    codice_corso CHAR(6) NOT NULL,
    voto INT NOT NULL,
    data DATE NOT NULL,
    PRIMARY KEY (cf_studente, codice_corso),
    FOREIGN KEY (cf_studente) REFERENCES Studente (cf),
    FOREIGN KEY (codice_corso) REFERENCES Corso (codice)
) ENGINE=InnoDB;
